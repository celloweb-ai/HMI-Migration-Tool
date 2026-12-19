//! The embedded fill model can propose neutral surface edits, never text removal.
//! This controller is shared by preview and export and keeps all source contours.
mod controller;
mod engine;
#[cfg(test)]
mod tests;

use anyhow::{ensure, Result};
use image::{GrayImage, RgbImage};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub(crate) const MODEL_SHA256: &str =
    "b55f5c408c16b1906ad6ba5b20bbcb1080ba80ed461961829efabcda685dab64";
pub(crate) const POLICY_ID: &str = "neutral-fill-v12/core5-rim1-text-title-veto/cpu/v2";
const MODEL: &[u8] = include_bytes!("../assets/models/neutral_fill_v12.onnx");
const PATCH: usize = 192;
const THRESHOLD: f64 = 0.95;
const MAX_CANDIDATES: usize = 256;

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct Report {
    pub eligible: usize,
    pub inferences: usize,
    pub cache_hits: usize,
    pub changed_pixels: usize,
    pub error: Option<String>,
}

pub(crate) fn identity() -> (&'static str, &'static str) {
    (MODEL_SHA256, POLICY_ID)
}

pub(crate) fn apply(
    source: &RgbImage,
    current: &mut RgbImage,
    protected: &GrayImage,
    page: &crate::model::Page,
    geometry: &crate::processing::ImageGeometry,
) -> Result<Report> {
    ensure!(
        source.dimensions() == current.dimensions(),
        "Geometria de preenchimentos incompatível"
    );
    ensure!(
        protected.dimensions() == source.dimensions(),
        "Máscara de preenchimentos incompatível"
    );
    let mut protected = protected.clone();
    controller::protect_text(&mut protected, page, geometry)?;
    let candidates = controller::candidates(source, current, &protected)?;
    if candidates.is_empty() {
        return Ok(Report::default());
    }
    let mut hasher = Sha256::new();
    hasher.update(source.width().to_le_bytes());
    hasher.update(source.height().to_le_bytes());
    hasher.update(source.as_raw());
    let digest: [u8; 32] = hasher.finalize().into();
    let mut engine = engine::shared()?;
    apply_candidates(current, &candidates, |candidate| {
        engine.score(source, candidate, digest)
    })
}

fn apply_candidates(
    current: &mut RgbImage,
    candidates: &[controller::Candidate],
    mut score: impl FnMut(&controller::Candidate) -> Result<(f64, bool)>,
) -> Result<Report> {
    let mut report = Report {
        eligible: candidates.len(),
        ..Report::default()
    };
    let mut accepted = Vec::new();
    // Build the complete plan first: a malformed output cannot leave half an image edited.
    for candidate in candidates {
        let (confidence, cached) = score(candidate)?;
        ensure!(
            confidence.is_finite() && (0.0..=1.0).contains(&confidence),
            "Saída de preenchimentos inválida"
        );
        if cached {
            report.cache_hits += 1;
        } else {
            report.inferences += 1;
        }
        if confidence >= THRESHOLD {
            accepted.push(candidate);
        }
    }
    for candidate in accepted {
        let [x, y, width, _] = candidate.bounds;
        for &index in &candidate.editable {
            let index = u32::from(index);
            current.put_pixel(
                x + index % width,
                y + index / width,
                image::Rgb(candidate.fill),
            );
            report.changed_pixels += 1;
        }
    }
    Ok(report)
}

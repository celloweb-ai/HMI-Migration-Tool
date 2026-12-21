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
pub(crate) const POLICY_ID: &str =
    "neutral-fill-v12/core5-rim1-text-title-veto/stream1024-plan256/cpu/v3";
const MODEL: &[u8] = include_bytes!("../assets/models/neutral_fill_v12.onnx");
const PATCH: usize = 192;
const THRESHOLD: f64 = 0.95;
const MAX_PROPOSALS: usize = 1024;
const MAX_PLAN_REGIONS: usize = 256;
const MAX_COMPONENT_WIDTH: usize = 100;
const MAX_COMPONENT_HEIGHT: usize = 160;
// Retain editable indices only, not the inference cores. This budget is at
// most half the old worst-case 256-candidate core+editable storage, leaving
// room for one transient candidate without increasing the previous ceiling.
const MAX_PLAN_PIXELS: usize = MAX_PLAN_REGIONS * MAX_COMPONENT_WIDTH * MAX_COMPONENT_HEIGHT;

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
    let mut plan = EditPlan::default();
    let mut frame: Option<[u8; 32]> = None;
    controller::visit_candidates(source, current, &protected, |candidate| {
        let digest = *frame.get_or_insert_with(|| {
            let mut hasher = Sha256::new();
            hasher.update(source.width().to_le_bytes());
            hasher.update(source.height().to_le_bytes());
            hasher.update(source.as_raw());
            hasher.finalize().into()
        });
        plan.examine(candidate, |candidate| {
            // Never retain the engine lock while scanning the next component.
            let mut engine = engine::shared()?;
            engine.score(source, candidate, digest)
        })
    })?;
    Ok(plan.apply(current))
}

struct PlannedEdit {
    bounds: [u32; 4],
    editable: Box<[u16]>,
    fill: [u8; 3],
}

#[derive(Default)]
struct EditPlan {
    report: Report,
    accepted: Vec<PlannedEdit>,
    editable_pixels: usize,
}

impl EditPlan {
    fn examine(
        &mut self,
        candidate: &controller::Candidate,
        score: impl FnOnce(&controller::Candidate) -> Result<(f64, bool)>,
    ) -> Result<()> {
        ensure!(
            self.report.eligible < MAX_PROPOSALS,
            "A imagem excede o limite de propostas de preenchimento ({MAX_PROPOSALS}); revise uma área menor"
        );
        self.report.eligible += 1;
        let (confidence, cached) = score(candidate)?;
        ensure!(
            confidence.is_finite() && (0.0..=1.0).contains(&confidence),
            "Saída de preenchimentos inválida"
        );
        if cached {
            self.report.cache_hits += 1;
        } else {
            self.report.inferences += 1;
        }
        if confidence >= THRESHOLD {
            ensure!(
                self.accepted.len() < MAX_PLAN_REGIONS,
                "A imagem excede o limite de regiões de preenchimento aprovadas ({MAX_PLAN_REGIONS}); revise uma área menor"
            );
            ensure!(
                candidate.editable.len() <= MAX_PLAN_PIXELS - self.editable_pixels,
                "O plano de preenchimentos excede o limite de memória"
            );
            self.accepted.push(PlannedEdit {
                bounds: candidate.bounds,
                editable: candidate.editable.clone().into_boxed_slice(),
                fill: candidate.fill,
            });
            self.editable_pixels += candidate.editable.len();
        }
        Ok(())
    }

    fn apply(mut self, current: &mut RgbImage) -> Report {
        // The complete stream and edit plan have passed every check. A late
        // failure drops this plan without touching the heuristically cleaned image.
        for candidate in self.accepted {
            let [x, y, width, _] = candidate.bounds;
            for &index in &candidate.editable {
                let index = u32::from(index);
                current.put_pixel(
                    x + index % width,
                    y + index / width,
                    image::Rgb(candidate.fill),
                );
                self.report.changed_pixels += 1;
            }
        }
        self.report
    }
}

#[cfg(test)]
fn apply_candidates(
    current: &mut RgbImage,
    candidates: &[controller::Candidate],
    mut score: impl FnMut(&controller::Candidate) -> Result<(f64, bool)>,
) -> Result<Report> {
    let mut plan = EditPlan::default();
    for candidate in candidates {
        plan.examine(candidate, &mut score)?;
    }
    Ok(plan.apply(current))
}

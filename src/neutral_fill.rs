//! The embedded fill model can propose neutral surface edits, never text removal.
//! This controller is shared by preview and export and keeps all source contours.
mod controller;
mod drawings;
mod engine;
mod static_plans;
mod structure;
pub(crate) use static_plans::StaticPlans;
#[cfg(test)]
mod tests;

use anyhow::{ensure, Result};
use image::{GrayImage, RgbImage};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub(crate) const MODEL_SHA256: &str =
    "b55f5c408c16b1906ad6ba5b20bbcb1080ba80ed461961829efabcda685dab64";
pub(crate) const POLICY_ID: &str =
    "neutral-fill-v12/core5-rim1-text-title-veto/stream1024-plan256/framed-raster/cpu/v8";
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
pub(crate) struct Oversized {
    /// Unresolved components only. Proven no-ops are reported separately.
    pub total: usize,
    pub intact_rules: Vec<[u32; 4]>,
    pub static_symbols: Vec<[u32; 4]>,
    pub neutralized_bars: Vec<[u32; 4]>,
    pub areas: Vec<([u32; 4], usize)>,
}
impl std::fmt::Display for Oversized {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Some(&([x, y, w, h], _)) = self.areas.first() else {
            return f.write_str("Preenchimento fora do limite.");
        };
        write!(f,"Preenchimento fora do limite em ({x}, {y}), {w} × {h} px. Revise os componentes localizados ({}/{}).", self.areas.len(),self.total)
    }
}
impl std::error::Error for Oversized {}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct Report {
    pub static_plans: Vec<static_plans::FrameProof>,
    pub eligible: usize,
    pub inferences: usize,
    pub cache_hits: usize,
    pub changed_pixels: usize,
    pub oversized: Oversized,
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
    geometry: &crate::image_geometry::ImageGeometry,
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
    // Station selectors can have a full dark face and no OCR token
    // on the second button. Their own cleanup owns both physical frames.
    for button in crate::experion_theme::station_button_bounds(source, page) {
        let (a, b, c, d) = button.to_pixel_rect(source.width(), source.height());
        for y in b..d {
            for x in a..c {
                protected.put_pixel(x, y, image::Luma([255]));
            }
        }
    }
    let mut plan = EditPlan::default();
    let mut frame: Option<[u8; 32]> = None;
    let observations = controller::visit_page(
        source,
        current,
        &protected,
        drawings::legend(page, geometry),
        |candidate| {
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
        },
    )?;
    plan.report.oversized = observations;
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
            "A imagem excede o limite de propostas de preenchimento ({MAX_PROPOSALS}) em {:?}. Revise uma área menor", candidate.bounds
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
                "A imagem excede o limite de regiões de preenchimento aprovadas ({MAX_PLAN_REGIONS}) em {:?}. Revise uma área menor", candidate.bounds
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

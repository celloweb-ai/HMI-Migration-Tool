use super::*;
use anyhow::Context;
use ort::{session::Session, value::Tensor};
use std::{
    collections::HashMap,
    sync::{Mutex, MutexGuard, OnceLock},
};

const CACHE_CAPACITY: usize = 1024;

#[derive(Default)]
pub(super) struct ScoreCache {
    scores: HashMap<[u8; 32], (f64, u64)>,
    clock: u64,
    generation: u64,
}
impl ScoreCache {
    fn read(&mut self, key: &[u8; 32]) -> Option<f64> {
        self.clock = self.clock.wrapping_add(1);
        self.scores.get_mut(key).map(|(score, tick)| {
            *tick = self.clock;
            *score
        })
    }
    fn insert(&mut self, key: [u8; 32], score: f64) {
        if self.scores.len() >= CACHE_CAPACITY {
            if let Some(oldest) = self
                .scores
                .iter()
                .min_by_key(|(_, (_, tick))| tick)
                .map(|(key, _)| *key)
            {
                self.scores.remove(&oldest);
            }
        }
        self.clock = self.clock.wrapping_add(1);
        self.scores.insert(key, (score, self.clock));
    }
    fn session(&mut self, generation: u64) {
        if generation != self.generation {
            self.scores.clear();
            self.generation = generation;
        }
    }
}

#[derive(Default)]
pub(super) struct Engine {
    session: Option<Session>,
    cache: ScoreCache,
}

pub(super) fn shared() -> Result<MutexGuard<'static, Engine>> {
    static ENGINE: OnceLock<Mutex<Engine>> = OnceLock::new();
    ENGINE.get_or_init(Default::default).lock().map_err(|_| {
        anyhow::anyhow!("Processamento de preenchimentos interrompido; reabra o aplicativo")
    })
}

pub(super) fn probability_score(probability: &[f32], core: &[u16]) -> Result<f64> {
    ensure!(
        probability.len() == PATCH * PATCH && !core.is_empty(),
        "Dimensões de preenchimentos inválidas"
    );
    ensure!(
        probability
            .iter()
            .all(|p| p.is_finite() && (0.0..=1.0).contains(p)),
        "Probabilidades de preenchimento inválidas"
    );
    let mut total = 0.;
    for &index in core {
        total += f64::from(
            *probability
                .get(usize::from(index))
                .context("Núcleo de preenchimento inválido")?,
        );
    }
    Ok(total / core.len() as f64)
}

impl Engine {
    pub(super) fn score(
        &mut self,
        source: &RgbImage,
        candidate: &controller::Candidate,
        frame: [u8; 32],
    ) -> Result<(f64, bool)> {
        self.score_in_generation(source, candidate, frame, crate::privacy::generation())
    }

    fn score_in_generation(
        &mut self,
        source: &RgbImage,
        candidate: &controller::Candidate,
        frame: [u8; 32],
        generation: u64,
    ) -> Result<(f64, bool)> {
        self.cache.session(generation);
        let mut hasher = Sha256::new();
        hasher.update(MODEL_SHA256);
        hasher.update(POLICY_ID);
        hasher.update(frame);
        for bound in candidate.bounds {
            hasher.update(bound.to_le_bytes());
        }
        for index in &candidate.core {
            hasher.update(index.to_le_bytes());
        }
        let key: [u8; 32] = hasher.finalize().into();
        if let Some(score) = self.cache.read(&key) {
            return Ok((score, true));
        }
        if self.session.is_none() {
            ensure!(
                format!("{:x}", Sha256::digest(MODEL)) == MODEL_SHA256,
                "Integridade do modelo de preenchimentos inválida"
            );
            let models = crate::ocr::models_dir()
                .context("Runtime de análise ausente; valide os arquivos do aplicativo")?;
            let environment = crate::ocr::shared_ort_environment(&models)?;
            self.session = Some(
                Session::builder(&environment)?
                    .with_execution_providers([ort::ep::CPU::default().build()])
                    .map_err(|error| anyhow::anyhow!("{error}"))?
                    .with_intra_threads(4)
                    .map_err(|error| anyhow::anyhow!("{error}"))?
                    .with_inter_threads(1)
                    .map_err(|error| anyhow::anyhow!("{error}"))?
                    .commit_from_memory(MODEL)?,
            );
        }
        let input = Tensor::from_array((
            [1usize, 3, PATCH, PATCH],
            controller::patch(source, candidate.bounds),
        ))?;
        let outputs = self
            .session
            .as_mut()
            .unwrap()
            .run(ort::inputs!["input"=>input])?;
        let (shape, probability) = outputs
            .get("fill_probs")
            .context("Saída de preenchimentos ausente")?
            .try_extract_tensor::<f32>()?;
        ensure!(
            shape.as_ref() == [1, 1, PATCH as i64, PATCH as i64],
            "Formato de saída de preenchimentos inválido"
        );
        let score = probability_score(probability, &candidate.core)?;
        self.cache.insert(key, score);
        Ok((score, false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_cache_reuses_scores_and_isolates_session_generations() {
        let mut cache = ScoreCache::default();
        for n in 0..CACHE_CAPACITY + 5 {
            cache.insert(Sha256::digest(n.to_le_bytes()).into(), 0.99);
        }
        assert_eq!(cache.scores.len(), CACHE_CAPACITY);
        assert_eq!(
            cache.read(&Sha256::digest(0usize.to_le_bytes()).into()),
            None
        );
        let key = Sha256::digest(CACHE_CAPACITY.to_le_bytes()).into();
        assert_eq!(cache.read(&key), Some(0.99));
        cache.session(1);
        assert_eq!(cache.read(&key), None);
    }

    #[test]
    fn embedded_model_matches_independent_cpu_reference_and_reuses_inference() {
        let mut source = RgbImage::from_pixel(128, 128, image::Rgb([192; 3]));
        for y in 29..51 {
            for x in 39..61 {
                source.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
        for y in 30..50 {
            for x in 40..60 {
                source.put_pixel(x, y, image::Rgb([128; 3]));
            }
        }
        let candidates =
            controller::candidates(&source, &source, &GrayImage::new(128, 128)).unwrap();
        let reference: serde_json::Value = serde_json::from_str(include_str!(
            "../../assets/models/neutral_fill_v12_reference.json"
        ))
        .unwrap();
        assert_eq!(reference["model_sha256"], MODEL_SHA256);
        let expected = reference["core_mean"].as_f64().unwrap();
        let tolerance = reference["tolerance"].as_f64().unwrap();
        let mut engine = Engine::default();
        let (score, cached) = engine
            .score_in_generation(&source, &candidates[0], [3; 32], 1)
            .unwrap();
        assert!(!cached);
        assert!(
            (score - expected).abs() < tolerance,
            "{score} != {expected}"
        );
        assert_eq!(
            engine
                .score_in_generation(&source, &candidates[0], [3; 32], 1)
                .unwrap(),
            (score, true)
        );
        let mut positive = source.clone();
        for y in 30..50 {
            for x in 40..60 {
                positive.put_pixel(x, y, image::Rgb([140; 3]));
            }
        }
        let (positive_score, cached) = engine
            .score_in_generation(&positive, &candidates[0], [4; 32], 1)
            .unwrap();
        assert!(!cached);
        assert!(
            (positive_score - reference["positive_core_mean"].as_f64().unwrap()).abs() < tolerance
        );
        assert!(positive_score >= THRESHOLD);
        let mut cleaned = positive.clone();
        let report = apply_candidates(&mut cleaned, &candidates, |candidate| {
            engine.score_in_generation(&positive, candidate, [4; 32], 1)
        })
        .unwrap();
        assert_eq!(report.changed_pixels, 18 * 18);
        assert_eq!(report.cache_hits, 1);
        for y in 0..128 {
            for x in 0..128 {
                assert_eq!(
                    *cleaned.get_pixel(x, y),
                    if (41..59).contains(&x) && (31..49).contains(&y) {
                        image::Rgb([192; 3])
                    } else {
                        *positive.get_pixel(x, y)
                    }
                );
            }
        }
        assert!(
            !engine
                .score_in_generation(&source, &candidates[0], [6; 32], 1)
                .unwrap()
                .1
        );
        assert!(
            !engine
                .score_in_generation(&source, &candidates[0], [3; 32], 2)
                .unwrap()
                .1
        );
    }
}

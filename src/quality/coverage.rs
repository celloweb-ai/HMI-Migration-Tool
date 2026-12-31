//! Independent, occurrence-level acceptance for a display or a sampled area.
//! The reference is only read after inference. It is never an OCR hint.
use super::*;
use crate::experion_theme::OccurrenceResult;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::Read;

#[derive(Deserialize, Serialize, Copy, Clone, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Scope {
    Sample,
    Full,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    source_page: u32,
    crop_rgb_sha256: String,
    dimensions: [u32; 2],
    scope: Scope,
    elements: Vec<Expected>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Expected {
    id: String,
    text: String,
    kind: Kind,
    box_px: [u32; 4],
    remove: bool,
}

#[derive(Serialize)]
pub(super) struct Coverage {
    source_page: u32,
    crop_rgb_sha256: String,
    dimensions: [u32; 2],
    scope: Option<Scope>,
    required: Option<usize>,
    matched: usize,
    missing_or_conflicting: Vec<Miss>,
    pub(super) unexpected_removals: Vec<u64>,
    /// Region IDs in a detected and actually cleared station control strip.
    excluded_navigation: Vec<u64>,
    pub(super) material_unverified: Vec<u64>,
    pub(super) all_required_matched: Option<bool>,
    pub(super) full_coverage: bool,
}

#[derive(Serialize)]
struct Miss {
    expected: Expected,
    reason: &'static str,
    candidate_uids: Vec<u64>,
}

fn locate(bounds: [u32; 4], size: [u32; 2]) -> Result<BoxN> {
    let [x, y, r, b] = bounds;
    let [w, h] = size;
    ensure!(
        x < r && r <= w && y < b && b <= h,
        "Coordenadas inválidas na referência de OCR"
    );
    Ok(BoxN {
        x: x as f32 / w as f32,
        y: y as f32 / h as f32,
        w: (r - x) as f32 / w as f32,
        h: (b - y) as f32 / h as f32,
    })
}

pub(super) fn evaluate(
    page: &Page,
    number: u32,
    crop: &image::RgbImage,
    reference: Option<&Path>,
    actions: &processing::AppliedActions,
) -> Result<Coverage> {
    let mut result = Coverage {
        source_page: number,
        crop_rgb_sha256: format!("{:x}", Sha256::digest(crop.as_raw())),
        dimensions: [crop.width(), crop.height()],
        scope: None,
        required: None,
        matched: 0,
        missing_or_conflicting: Vec::new(),
        unexpected_removals: Vec::new(),
        excluded_navigation: actions
            .0
            .iter()
            .filter_map(|(&uid, a)| {
                (a.kind == Kind::Unit
                    && a.remove
                    && a.policy_action == "remove_navigation"
                    && a.proof == Some(OccurrenceResult::Cleared)
                    && !a.unverified)
                    .then_some(uid)
            })
            .collect(),
        material_unverified: actions
            .0
            .iter()
            .filter_map(|(&uid, action)| action.unverified.then_some(uid))
            .collect(),
        all_required_matched: None,
        full_coverage: false,
    };
    let Some(path) = reference else {
        return Ok(result);
    };
    let mut bytes = Vec::new();
    const LIMIT: u64 = 4 * 1024 * 1024;
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= LIMIT,
        "Referência de OCR acima de 4 MiB"
    );
    let spec: Reference = serde_json::from_slice(&bytes).context("Referência de OCR inválida")?;
    ensure!(
        spec.source_page == number
            && spec.dimensions == result.dimensions
            && spec.crop_rgb_sha256 == result.crop_rgb_sha256,
        "A referência de OCR não corresponde à página ou aos pixels do recorte"
    );
    result.measure(page, spec, actions)?;
    Ok(result)
}

impl Coverage {
    pub(super) fn verified(&self, inspection_passed: bool) -> bool {
        inspection_passed && self.full_coverage && self.material_unverified.is_empty()
    }

    fn measure(
        &mut self,
        page: &Page,
        spec: Reference,
        actions: &processing::AppliedActions,
    ) -> Result<()> {
        let n = spec.elements.len();
        ensure!(
            (1..=4096).contains(&n),
            "Informe entre 1 e 4096 elementos de referência"
        );
        self.scope = Some(spec.scope);
        self.required = Some(n);
        let observed: Vec<_> = page
            .regions
            .iter()
            .filter_map(|r| Some((r, r.rect.clipped_local(page.crop)?)))
            .collect();
        let mut ids = HashSet::new();
        let mut claims = HashMap::new();
        let mut matches = Vec::with_capacity(n);
        for elem in &spec.elements {
            ensure!(
                !elem.id.trim().is_empty()
                    && ids.insert(elem.id.trim())
                    && !elem.text.trim().is_empty(),
                "Identificador duplicado ou campo vazio na referência de OCR"
            );
            let area = locate(elem.box_px, self.dimensions)?;
            let mut nearby = Vec::new();
            let mut exact = Vec::new();
            for &(r, b) in &observed {
                if !area.contains_center(b) || !b.contains_center(area) || b.iou(area) < 0.35 {
                    continue;
                }
                if nearby.len() < 8 {
                    nearby.push(r.uid);
                }
                if !r.manual
                    && actions.0.get(&r.uid).is_some_and(|action| {
                        if action.remove != elem.remove
                            || matches!(
                                action.proof,
                                Some(
                                    OccurrenceResult::VerifiedSymbol
                                        | OccurrenceResult::UnchangedFragment
                                )
                            )
                        {
                            return false;
                        }
                        // A preserved high/low limit has the same meaning on
                        // the normalized drawing whatever its input polarity.
                        if matches!(elem.kind, Kind::Alarm | Kind::ActiveAlarm)
                            && crate::model::seals::semantic_kind(&elem.text) == Some(Kind::Alarm)
                        {
                            return !elem.remove
                                && action.proof == Some(OccurrenceResult::Preserved)
                                && matches!(action.kind, Kind::Alarm | Kind::ActiveAlarm)
                                && r.text.trim().eq_ignore_ascii_case(elem.text.trim());
                        }
                        r.text.trim() == elem.text.trim()
                            && (r.kind == elem.kind || action.kind == elem.kind)
                    })
                    && r.review_choice != Some(ReviewChoice::Pending)
                    && !r.blocks_export()
                {
                    *claims.entry(r.uid).or_insert(0usize) += 1;
                    if exact.len() < 2 {
                        exact.push(r.uid);
                    }
                }
            }
            matches.push((nearby, exact));
        }
        // No greedy reuse of a nearby repeated value. Two candidates or two
        // claims on one detection always require a review of the reference.
        let mut used = HashSet::new();
        for (expected, (nearby, exact)) in spec.elements.into_iter().zip(matches) {
            if let [uid] = exact.as_slice() {
                if claims[uid] == 1 {
                    used.insert(*uid);
                    self.matched += 1;
                    continue;
                }
            }
            let reason = if nearby.is_empty() {
                "missing"
            } else if exact.is_empty() {
                "text_role_or_action"
            } else {
                "ambiguous"
            };
            self.missing_or_conflicting.push(Miss {
                expected,
                reason,
                candidate_uids: nearby,
            });
        }
        if spec.scope == Scope::Full {
            self.unexpected_removals = observed
                .iter()
                .filter_map(|(r, _)| {
                    (actions.0.get(&r.uid).is_some_and(|a| a.remove)
                        && !used.contains(&r.uid)
                        && self.excluded_navigation.binary_search(&r.uid).is_err())
                    .then_some(r.uid)
                })
                .collect();
        }
        self.all_required_matched = Some(self.matched == n);
        self.full_coverage =
            spec.scope == Scope::Full && self.matched == n && self.unexpected_removals.is_empty();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn actions(p: &Page) -> processing::AppliedActions {
        processing::AppliedActions::from_checks(p, &Settings::default().operational(), &[], &[])
    }

    fn evaluate(
        p: &Page,
        n: u32,
        image: &image::RgbImage,
        path: Option<&Path>,
    ) -> Result<Coverage> {
        super::evaluate(p, n, image, path, &actions(p))
    }
    fn sample() -> Page {
        let mut p = Page::new(0, "Fixture".into(), Source::Image("example.png".into()));
        p.crop = BoxN {
            x: 0.25,
            y: 0.25,
            w: 0.5,
            h: 0.5,
        };
        for x in [5, 60] {
            let rect = locate([x, 10, x + 30, 30], [100, 100])
                .unwrap()
                .global(p.crop);
            p.regions.push(
                serde_json::from_value(serde_json::json!({
                    "text":"PI-42","kind":"Tag","rect":rect,"remove":false
                }))
                .unwrap(),
            );
        }
        p
    }
    fn spec(scope: Scope) -> Reference {
        Reference {
            source_page: 1,
            crop_rgb_sha256: String::new(),
            dimensions: [100, 100],
            scope,
            elements: [5, 60]
                .into_iter()
                .map(|x| Expected {
                    id: x.to_string(),
                    text: "PI-42".into(),
                    box_px: [x, 10, x + 30, 30],
                    kind: Kind::Tag,
                    remove: false,
                })
                .collect(),
        }
    }
    fn check(p: &Page, spec: Reference) -> Result<Coverage> {
        let mut c = evaluate(p, 1, &image::RgbImage::new(100, 100), None)?;
        c.measure(p, spec, &actions(p))?;
        Ok(c)
    }
    #[test]
    fn inferred_status_proof_overrides_raw_action_and_detects_unlisted_removals() {
        use crate::experion_theme::{OccurrenceCheck, OccurrenceResult};
        let mut p = sample();
        p.regions[0].text = "NORMAL".into();
        p.regions[0].kind = Kind::Label;
        let id = p.regions[0].uid;
        let check = |outcome, expected_remove: Option<bool>| {
            let measured = OccurrenceCheck {
                region_uid: id,
                kind: Kind::Status,
                result: outcome,
                evidence: None,
                source_ink: 74,
                retained_ink: 0,
                overlapping_labels: vec![],
            };
            let observed = processing::AppliedActions::from_checks(
                &p,
                &Settings::default().operational(),
                &[measured],
                &[id],
            );
            let mut c =
                super::evaluate(&p, 1, &image::RgbImage::new(100, 100), None, &observed).unwrap();
            let mut reference = spec(Scope::Full);
            if let Some(remove) = expected_remove {
                reference.elements[0].kind = Kind::Label;
                reference.elements[0].text = "NORMAL".into();
                reference.elements[0].remove = remove;
            } else {
                reference.elements.remove(0);
            }
            c.measure(&p, reference, &observed).unwrap();
            c
        };
        let correct = check(OccurrenceResult::Cleared, Some(true));
        assert!(correct.verified(true));
        assert!(!correct.verified(false));
        let wrong = check(OccurrenceResult::Cleared, Some(false));
        assert_eq!(wrong.matched, 1);
        assert_eq!(wrong.unexpected_removals, vec![id]);
        assert_eq!(
            check(OccurrenceResult::Cleared, None).unexpected_removals,
            vec![id]
        );
        let partial = check(OccurrenceResult::Inconclusive, Some(true));
        assert!(partial.full_coverage);
        assert_eq!(partial.material_unverified, vec![id]);
        assert!(!partial.verified(true));
        assert!(!p.regions[0].remove && p.regions[0].kind == Kind::Label);
    }
    #[test]
    fn a_verified_graphic_cannot_substitute_for_a_referenced_ampere_unit() {
        use crate::experion_theme::{OccurrenceCheck, OccurrenceEvidence, OccurrenceResult};
        let mut p = sample();
        p.regions[0].text = "A".into();
        p.regions[0].kind = Kind::Unit;
        let id = p.regions[0].uid;
        for matched in [0, 99, 100] {
            let measured = OccurrenceCheck {
                region_uid: id,
                kind: Kind::Unit,
                result: OccurrenceResult::VerifiedSymbol,
                evidence: (matched != 0).then_some(OccurrenceEvidence {
                    method: "command_strokes_and_warning_triangle",
                    samples: 100,
                    matched,
                }),
                source_ink: 70,
                retained_ink: 10,
                overlapping_labels: vec![],
            };
            let observed = processing::AppliedActions::from_checks(
                &p,
                &Settings::default().operational(),
                &[measured],
                &[],
            );
            let mut c =
                super::evaluate(&p, 1, &image::RgbImage::new(100, 100), None, &observed).unwrap();
            assert_eq!(c.material_unverified.contains(&id), matched != 100);
            let mut reference = spec(Scope::Full);
            reference.elements[0].text = "A".into();
            reference.elements[0].kind = Kind::Unit;
            c.measure(&p, reference, &observed).unwrap();
            assert_eq!(c.matched, 1);
            assert!(!c.verified(true));
        }
    }

    fn measure_first(
        p: &Page,
        expected: Option<(Kind, bool)>,
        result: OccurrenceResult,
        method: &'static str,
    ) -> Coverage {
        use crate::experion_theme::{OccurrenceCheck, OccurrenceEvidence};
        let first = &p.regions[0];
        let measured = OccurrenceCheck {
            region_uid: first.uid,
            kind: first.kind,
            result,
            evidence: Some(OccurrenceEvidence {
                method,
                samples: 20,
                matched: 20,
            }),
            source_ink: 20,
            retained_ink: 20,
            overlapping_labels: vec![],
        };
        let actions = processing::AppliedActions::from_checks(
            p,
            &Settings::default().operational(),
            &[measured],
            &[],
        );
        let mut c = super::evaluate(p, 1, &image::RgbImage::new(100, 100), None, &actions).unwrap();
        let mut reference = spec(Scope::Full);
        if let Some((kind, remove)) = expected {
            reference.elements[0].text = first.text.to_ascii_uppercase();
            reference.elements[0].kind = kind;
            reference.elements[0].remove = remove;
        } else {
            reference.elements.remove(0);
        }
        c.measure(p, reference, &actions).unwrap();
        c
    }
    #[test]
    fn reference_accepts_only_proven_retained_limit_roles() {
        let mut page = sample();
        for kind in [Kind::Alarm, Kind::ActiveAlarm] {
            page.regions[0].kind = kind;
            for text in ["L", "LL", "ll", "H", "HH"] {
                page.regions[0].text = text.into();
                for wanted in [Kind::Alarm, Kind::ActiveAlarm] {
                    let check = |remove, result| {
                        measure_first(&page, Some((wanted, remove)), result, "alarm_strokes")
                    };
                    assert!(check(false, OccurrenceResult::Preserved).verified(true));
                    assert_eq!(check(true, OccurrenceResult::Preserved).matched, 1);
                    assert_eq!(check(false, OccurrenceResult::Inconclusive).matched, 1);
                    assert_eq!(check(false, OccurrenceResult::LostAlarm).matched, 1);
                }
            }
        }
        page.regions[0].kind = Kind::Unit;
        page.regions[0].text = "L".into();
        assert_eq!(
            measure_first(
                &page,
                Some((Kind::Alarm, false)),
                OccurrenceResult::Preserved,
                "identical_luminance"
            )
            .matched,
            1
        );
    }
    #[test]
    fn complete_engineering_reference_excludes_only_proven_station_controls() {
        let mut page = sample();
        page.regions[0].kind = Kind::Unit;
        page.regions[0].text = "G".into();
        let uid = page.regions[0].uid;
        let station = measure_first(&page, None, OccurrenceResult::Cleared, "station_navigation");
        assert!(station.verified(true));
        assert_eq!(station.excluded_navigation, vec![uid]);
        let process = measure_first(&page, None, OccurrenceResult::Cleared, "restored_readout");
        assert!(!process.verified(true));
        assert!(process.excluded_navigation.is_empty());
        assert_eq!(process.unexpected_removals, vec![uid]);
    }
    #[test]
    fn fragment_identity_preserves_pixels_but_cannot_prove_a_unit() {
        let mut page = sample();
        page.regions[0].kind = Kind::Unit;
        page.regions[0].text = "C".into();
        let check = |result| {
            measure_first(
                &page,
                Some((Kind::Unit, false)),
                result,
                "identical_fragment_and_context",
            )
        };
        let fragment = check(OccurrenceResult::UnchangedFragment);
        assert!(fragment.material_unverified.is_empty());
        assert_eq!(fragment.matched, 1);
        assert!(!fragment.verified(true));
        assert!(check(OccurrenceResult::Preserved).verified(true));
    }
    #[test]
    fn coverage_requires_every_distinct_occurrence_and_correct_role() {
        let mut p = sample();
        let c = check(&p, spec(Scope::Full)).unwrap();
        assert!(c.full_coverage && c.matched == 2);
        let c = check(&p, spec(Scope::Sample)).unwrap();
        assert!(!c.full_coverage && c.all_required_matched == Some(true));
        p.regions[0].kind = Kind::Label;
        assert_eq!(check(&p, spec(Scope::Full)).unwrap().matched, 1);
        p.regions[0].kind = Kind::Tag;
        p.regions[0].review_choice = Some(ReviewChoice::Pending);
        assert_eq!(check(&p, spec(Scope::Full)).unwrap().matched, 1);
        p.regions[0].review_choice = None;
        p.regions[0].manual = true;
        assert_eq!(check(&p, spec(Scope::Full)).unwrap().matched, 1);
        p.regions.pop();
        let c = check(&p, spec(Scope::Full)).unwrap();
        assert_eq!(c.matched, 0);
        assert_eq!(c.missing_or_conflicting[1].reason, "missing");
    }
    #[test]
    fn coverage_rejects_duplicate_claims_conflicting_actions_and_bad_rectangles() {
        let mut p = sample();
        let mut s = spec(Scope::Full);
        s.elements[1].box_px = s.elements[0].box_px;
        assert_eq!(check(&p, s).unwrap().matched, 0);
        let mut s = spec(Scope::Full);
        s.elements[0].box_px = [90, 20, 120, 30];
        assert!(check(&p, s).is_err());
        let mut s = spec(Scope::Full);
        s.elements[0].remove = true;
        assert_eq!(check(&p, s).unwrap().matched, 1);
        let mut s = spec(Scope::Full);
        s.elements[0].id = s.elements[1].id.clone();
        assert!(check(&p, s).is_err());
        let mut s = spec(Scope::Full);
        s.elements.clear();
        assert!(check(&p, s).is_err());
        let mut extra = p.regions[0].clone();
        extra.uid = new_region_id();
        p.regions.push(extra);
        assert_eq!(check(&p, spec(Scope::Full)).unwrap().matched, 1);
        p.regions[2].kind = Kind::Status;
        p.regions[2].remove = true;
        let c = check(&p, spec(Scope::Full)).unwrap();
        assert!(c.all_required_matched == Some(true) && !c.full_coverage);
        assert_eq!(c.unexpected_removals.len(), 1);
    }
    #[test]
    fn coverage_never_certifies_a_missing_or_stale_reference() {
        let img = image::RgbImage::new(100, 100);
        let p = sample();
        let c = evaluate(&p, 1, &img, None).unwrap();
        assert!(c.required.is_none() && c.all_required_matched.is_none() && !c.full_coverage);
        let file = std::env::temp_dir().join(format!(
            "ocr-ref-{}-{}.json",
            std::process::id(),
            new_region_id()
        ));
        let json = serde_json::json!({"scope":"full","source_page":1,"dimensions":[100,100],
          "crop_rgb_sha256":c.crop_rgb_sha256,"elements":spec(Scope::Full).elements});
        fs::write(&file, serde_json::to_vec(&json).unwrap()).unwrap();
        assert!(evaluate(&p, 1, &img, Some(&file)).unwrap().full_coverage);
        assert!(evaluate(&p, 2, &img, Some(&file)).is_err());
        let mut changed = img;
        changed.put_pixel(0, 0, image::Rgb([1, 0, 0]));
        assert!(evaluate(&p, 1, &changed, Some(&file)).is_err());
        fs::remove_file(&file).unwrap();
    }
}

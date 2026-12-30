//! A different document revision cannot inherit a mask just because text
//! happened to be detected at the old coordinates.
use super::{covered_fraction, seals, spatial::Spatial, Kind, Page, Region, ReviewChoice};
use std::collections::HashSet;

fn same_occurrence(old: &Region, new: &Region) -> bool {
    old.kind == new.kind
        && !old.text.trim().is_empty()
        && old.text.trim() == new.text.trim()
        && covered_fraction(old.rect, new.rect) >= 0.8
        && covered_fraction(new.rect, old.rect) >= 0.8
        && new.review_choice != Some(ReviewChoice::Pending)
        && (!old.remove
            || (seals::confirmed(new)
                && (new.kind != Kind::Value || new.numeric_unit_is_separated())
                && (new.kind != Kind::ActiveAlarm || seals::proven_active_alarm(new))))
}

impl Page {
    pub(crate) fn ocr_reclassified(&self, region: &Region) -> bool {
        region.manual
            && region.remove
            && region.review_choice == Some(ReviewChoice::Remove)
            && self.ocr_reclassifications.contains_key(&region.uid)
    }

    pub(crate) fn clear_ocr_reclassification(&mut self, uid: u64) {
        self.ocr_reclassifications.remove(&uid);
    }

    pub(super) fn prune_ocr_reclassifications(&mut self) {
        if self.ocr_reclassifications.is_empty() {
            return;
        }
        let live: HashSet<_> = self
            .regions
            .iter()
            .filter(|r| self.ocr_reclassified(r))
            .map(|r| r.uid)
            .collect();
        self.ocr_reclassifications
            .retain(|uid, _| live.contains(uid));
    }

    /// Only current detections are allowed to own glyphs after a source change.
    /// Never run the same-source center-based de-duplication on a stale mask.
    pub(crate) fn replace_changed_ocr_regions(&mut self, mut fresh: Vec<Region>) -> Vec<String> {
        self.touch_review();
        let previous = std::mem::take(&mut self.regions);
        let manual: Vec<_> = previous.iter().filter(|r| r.manual).collect();
        let mut warnings = Vec::new();
        if !manual.is_empty() {
            let current = Spatial::new(fresh.iter().enumerate().map(|(i, r)| (i, r.rect)));
            let prior = Spatial::new(manual.iter().enumerate().map(|(i, r)| (i, r.rect)));
            let mut used: HashSet<_> = manual.iter().map(|r| r.uid).collect();
            for r in &mut fresh {
                while !used.insert(r.uid) {
                    r.uid = super::new_region_id();
                }
            }
            let mut preserved_ids = HashSet::new();
            for (index, old) in manual.iter().enumerate() {
                if old.kind == Kind::Protect {
                    // A legacy protection is not an eraser. Keep it alongside
                    // newly recognized labels and units, never in their place.
                    fresh.push((*old).clone());
                    continue;
                }
                let Some(nearby) = current.query(old.rect) else {
                    warnings.push(format!("Origem alterada. Confira a região {}. Há sobreposições demais para confirmar a decisão.", old.uid));
                    continue;
                };
                let overlap: Vec<_> = nearby
                    .into_iter()
                    .filter(|&i| {
                        let rect = fresh[i].rect;
                        covered_fraction(old.rect, rect) >= 0.5
                            || covered_fraction(rect, old.rect) >= 0.5
                    })
                    .collect();
                if let [i] = overlap.as_slice() {
                    let r = &mut fresh[*i];
                    let unique_owner = prior.query(r.rect).is_some_and(|ids| {
                        ids.into_iter().all(|id| {
                            id == index
                                || (covered_fraction(manual[id].rect, r.rect) < 0.5
                                    && covered_fraction(r.rect, manual[id].rect) < 0.5)
                        })
                    });
                    if unique_owner && same_occurrence(old, r) {
                        r.uid = old.uid;
                        preserved_ids.insert(old.uid);
                        r.choose(old.review_choice.unwrap_or(if old.remove {
                            ReviewChoice::Remove
                        } else {
                            ReviewChoice::Keep
                        }));
                        continue;
                    }
                }
                // A conflict must not grant a fresh erase request or mutate
                // the identity of the new text. Static items stay in place.
                for &i in &overlap {
                    let r = &mut fresh[i];
                    if matches!(r.kind, Kind::Value | Kind::Status | Kind::ActiveAlarm)
                        && !seals::preserved_alarm_limit(r)
                        && !seals::preserved_badge(r)
                    {
                        r.choose(ReviewChoice::Pending);
                    }
                }
                let target = overlap
                    .first()
                    .map(|&i| format!("{} (#{})", fresh[i].text, fresh[i].uid))
                    .unwrap_or_else(|| format!("#{}", old.uid));
                warnings.push(format!(
                    "Origem alterada. Confira {target}. A decisão anterior sobre {} não foi reaplicada.", old.text));
            }
            self.ocr_reclassifications
                .retain(|id, _| preserved_ids.contains(id));
        }
        self.regions = fresh;
        self.pipeline_version = crate::versions::PAGE_ANALYSIS;
        self.apply_operational_policy();
        self.prune_ocr_reclassifications();
        warnings
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BoxN, Source, SourceVersion};

    fn source(revision: u8) -> SourceVersion {
        SourceVersion {
            length: 100,
            modified: None,
            sha256: Some([revision; 32]),
        }
    }

    fn region(text: &str, kind: Kind) -> Region {
        let rect = BoxN {
            x: 0.2,
            y: 0.3,
            w: 0.15,
            h: 0.03,
        };
        serde_json::from_value(serde_json::json!({
            "text": text, "kind": kind, "rect": rect,
            "remove":kind==Kind::Status, "confidence":0.99,
            "independently_confirmed":true
        }))
        .unwrap()
    }

    fn page_with_decision() -> Page {
        let mut p = Page::new(0, "source".into(), Source::Image("missing.png".into()));
        p.analysis_source_version = Some(source(1));
        let mut old = region("AUTO", Kind::Status);
        old.choose(ReviewChoice::Remove);
        p.regions.push(old);
        p
    }

    #[test]
    fn changed_origin_preserves_current_units_limits_and_tags_in_place_of_stale_status() {
        for (text, kind) in [
            ("DegC", Kind::Unit),
            ("bar", Kind::Unit),
            ("%", Kind::Unit),
            ("L", Kind::Alarm),
            ("LL", Kind::Alarm),
            ("H", Kind::Alarm),
            ("HH", Kind::ActiveAlarm),
            ("PI-7712", Kind::Tag),
        ] {
            let mut page = page_with_decision();
            let current = region(text, kind);
            let mut control = region("bar", Kind::Unit);
            control.rect.x = 0.7;
            page.apply_ocr_result(vec![current.clone(), control.clone()], 0., source(2));
            assert_eq!(page.regions.len(), 2);
            let [a, b] = &page.regions[..] else {
                unreachable!()
            };
            assert_eq!((a.uid, a.kind, a.text.as_str()), (current.uid, kind, text));
            assert!(!a.remove && !a.manual);
            assert_eq!(b.uid, control.uid);
            assert!(!b.remove && !b.manual);
            assert!(page
                .warnings
                .iter()
                .any(|w| w.contains(text) && w.contains("AUTO")));
        }
    }

    #[test]
    fn changed_origin_rebinds_only_unique_matching_decisions_without_fallback_to_center() {
        for revision in [1, 2] {
            let mut page = page_with_decision();
            let old = page.regions[0].uid;
            let current = region("AUTO", Kind::Status);
            page.apply_ocr_result(vec![current], 0., source(revision));
            assert_eq!(page.regions.len(), 1);
            assert_eq!(page.regions[0].uid, old);
            assert!(page.regions[0].manual && page.regions[0].remove);
        }
        for fresh in [
            vec![region("RUN", Kind::Status)],
            vec![region("AUTO", Kind::Status), region("AUTO", Kind::Status)],
            vec![region("AUTO", Kind::Status), region("bar", Kind::Unit)],
            vec![],
        ] {
            let mut page = page_with_decision();
            let n = fresh.len();
            page.apply_ocr_result(fresh, 0., source(2));
            assert_eq!(page.regions.len(), n);
            assert!(page.regions.iter().all(|r| !r.remove));
            assert!(page
                .regions
                .iter()
                .filter(|r| r.kind == Kind::Status)
                .all(|r| r.review_choice == Some(ReviewChoice::Pending)));
        }
    }
}

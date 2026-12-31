//! Report the disposable render plan and its final pixel evidence alongside
//! (not in place of) the OCR record. A reference is never a render input.
use super::*;
use crate::experion_theme::QaGateReport;
use crate::model::ReviewChoice;
use std::collections::{BTreeMap, HashSet};

#[derive(serde::Serialize)]
pub(crate) struct AppliedAction {
    source_kind: Kind,
    requested_remove: bool,
    pub kind: Kind,
    pub policy_action: &'static str,
    pub proof: Option<OccurrenceResult>,
    pub reclassified_from: Option<ReviewChoice>,
    pub remove: bool,
    pub unverified: bool,
}

#[derive(serde::Serialize)]
#[serde(transparent)]
pub(crate) struct AppliedActions(pub BTreeMap<u64, AppliedAction>);

impl AppliedActions {
    pub(crate) fn new(
        page: &Page,
        settings: &Settings,
        qa: &QaGateReport,
        frame: &ImageGeometry,
    ) -> Self {
        let mut actions =
            Self::from_checks(page, settings, &qa.occurrences, &qa.inferred_state_fields);
        // Station controls can be in the OCR crop but outside the final
        // fitted display. They are not unverified engineering units.
        for r in &page.regions {
            if frame.map_rect(r.rect).is_none() {
                actions.0.remove(&r.uid);
            }
        }
        actions
    }

    pub(crate) fn from_checks(
        page: &Page,
        settings: &Settings,
        checks: &[OccurrenceCheck],
        inferred: &[u64],
    ) -> Self {
        use OccurrenceResult::*;
        let checks: HashMap<_, _> = checks.iter().map(|c| (c.region_uid, c)).collect();
        let inferred: HashSet<_> = inferred.iter().copied().collect();
        let mut items = BTreeMap::new();
        for r in &page.regions {
            if r.rect.clipped_local(page.crop).is_none() {
                continue;
            }
            let check = checks.get(&r.uid);
            let kind = check.map(|c| c.kind).unwrap_or_else(|| {
                if inferred.contains(&r.uid) {
                    Kind::Status
                } else {
                    r.kind
                }
            });
            let proof = check.map(|c| c.result);
            let planned = if inferred.contains(&r.uid) || kind == Kind::Status && r.kind != kind {
                "remove_status"
            } else {
                removal_action(r, page, settings)
            };
            let remove = match proof {
                Some(Cleared) => true,
                Some(Preserved | VerifiedSymbol | UnchangedFragment | Residual | Protected) => {
                    false
                }
                _ => planned != "preserved",
            };
            let policy_action = match proof {
                Some(Cleared)
                    if kind == Kind::Unit
                        && check.is_some_and(|c| {
                            c.evidence.as_ref().is_some_and(|e| {
                                e.method == "station_navigation" && e.samples > 0 && e.matched > 0
                            })
                        }) =>
                {
                    "remove_navigation"
                }
                Some(Cleared) if kind == Kind::Status => "remove_status",
                Some(Cleared) if kind == Kind::Value => "remove_value",
                Some(Protected) => "protected",
                Some(Preserved) => "preserved",
                Some(VerifiedSymbol) => "verified_symbol",
                Some(UnchangedFragment) => "unchanged_fragment",
                Some(LostUnit) => "lost_unit",
                Some(LostAlarm) => "lost_alarm",
                Some(Residual) => "residual",
                _ => planned,
            };
            let unverified = match proof {
                Some(Cleared | Preserved) => false,
                Some(VerifiedSymbol | UnchangedFragment) => !check.is_some_and(|c| {
                    (c.kind == Kind::Unit
                        || c.result == UnchangedFragment
                            && matches!(c.kind, Kind::Alarm | Kind::ActiveAlarm))
                        && c.evidence
                            .as_ref()
                            .is_some_and(|e| e.samples > 0 && e.samples == e.matched)
                }),
                Some(_) => true,
                None => remove || kind == Kind::Unit || alarm::is_limit(r),
            };
            items.insert(
                r.uid,
                AppliedAction {
                    source_kind: r.kind,
                    requested_remove: r.remove,
                    kind,
                    remove,
                    policy_action,
                    proof,
                    unverified,
                    reclassified_from: page
                        .ocr_reclassifications
                        .get(&r.uid)
                        .copied()
                        .filter(|_| page.ocr_reclassified(r)),
                },
            );
        }
        Self(items)
    }
}

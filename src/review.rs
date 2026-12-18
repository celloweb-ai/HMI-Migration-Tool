//! Occurrence identity and review policy shared by UI, QA and inventory.
use crate::model::{BoxN, Kind, Page, Region, ReviewChoice, Settings};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ReadoutLink {
    pub value: BoxN,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_uid: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag_uid: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_uid: Option<u64>,
    pub tag: Option<BoxN>,
    pub unit: Option<BoxN>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Occurrence {
    pub value: usize,
    pub tag: Option<usize>,
    pub unit: Option<usize>,
}

fn unique(mut candidates: Vec<(usize, f32)>) -> Option<usize> {
    candidates.sort_by(|a, b| a.1.total_cmp(&b.1));
    let first = candidates.first()?;
    (candidates
        .get(1)
        .is_none_or(|other| other.1 > first.1 * 1.3 + 0.003))
    .then_some(first.0)
}
fn unit_score(v: &Region, u: &Region) -> Option<f32> {
    let height = v.rect.h.max(u.rect.h);
    let dy = (v.rect.y + v.rect.h / 2. - u.rect.y - u.rect.h / 2.).abs();
    let gap = u.rect.x - v.effective_numeric_rect().x - v.effective_numeric_rect().w;
    (dy < height * 0.65 && gap >= -height * 0.2 && gap < height * 4.)
        .then_some(gap.max(0.) + dy * 2.)
}
pub fn occurrences(page: &Page) -> Vec<Occurrence> {
    let values: Vec<_> = page
        .regions
        .iter()
        .enumerate()
        .filter(|(_, r)| r.kind == Kind::Value)
        .collect();
    values
        .iter()
        .map(|&(index, v)| {
            if let Some(link) = page.readout_links.iter().find(|link| {
                link.value_uid.map_or_else(
                    || {
                        link.value == v.rect
                            && values
                                .iter()
                                .filter(|(_, other)| other.rect == v.rect)
                                .count()
                                == 1
                    },
                    |id| id == v.uid,
                )
            }) {
                let resolve = |uid: Option<u64>, rect: Option<BoxN>, kind| {
                    if let Some(uid) = uid {
                        return page
                            .regions
                            .iter()
                            .position(|r| r.uid == uid && r.kind == kind);
                    }
                    rect.and_then(|rect| {
                        let matches: Vec<_> = page
                            .regions
                            .iter()
                            .enumerate()
                            .filter(|(_, r)| r.kind == kind && r.rect == rect)
                            .map(|(i, _)| i)
                            .collect();
                        (matches.len() == 1).then(|| matches[0])
                    })
                };
                return Occurrence {
                    value: index,
                    tag: resolve(link.tag_uid, link.tag, Kind::Tag),
                    unit: resolve(link.unit_uid, link.unit, Kind::Unit),
                };
            }
            let unit = unique(
                page.regions
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| {
                        r.kind == Kind::Unit
                            && !page
                                .readout_links
                                .iter()
                                .any(|link| link.value != v.rect && link.unit == Some(r.rect))
                    })
                    .filter_map(|(i, u)| unit_score(v, u).map(|s| (i, s)))
                    .collect(),
            )
            .filter(|&unit| {
                unique(
                    values
                        .iter()
                        .filter_map(|&(i, v)| unit_score(v, &page.regions[unit]).map(|s| (i, s)))
                        .collect(),
                ) == Some(index)
            });
            let tag = unique(
                page.regions
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.kind == Kind::Tag)
                    .filter_map(|(i, t)| {
                        let h = t.rect.h.max(v.rect.h);
                        let dy = v.rect.y - t.rect.y;
                        let dx = (v.rect.x + v.rect.w / 2. - t.rect.x - t.rect.w / 2.).abs();
                        let same_row = dy.abs() < h * 0.8 && t.rect.x <= v.rect.x;
                        let above = dy >= 0. && dy < h * 5. && dx < (v.rect.w + t.rect.w) * 0.75;
                        ((same_row && v.rect.x - t.rect.x - t.rect.w < h * 6.) || above)
                            .then_some((i, dx + dy.abs() * 1.5))
                    })
                    .collect(),
            );
            Occurrence {
                value: index,
                tag,
                unit,
            }
        })
        .collect()
}
pub fn conflict(page: &Page, index: usize) -> Option<&'static str> {
    if !page.regions.get(index)?.remove {
        return None;
    }
    prospective_conflict(page, index)
}
pub fn prospective_conflict(page: &Page, index: usize) -> Option<&'static str> {
    let r = page.regions.get(index)?;
    if !matches!(r.kind, Kind::Value | Kind::Unit | Kind::Status) {
        return None;
    }
    let target = if r.kind == Kind::Value {
        r.effective_numeric_rect()
    } else {
        r.rect
    };
    page.regions.iter().enumerate().find_map(|(i, other)| {
        if i == index || target.iou(other.rect) <= 0. {
            return None;
        }
        if other.kind == Kind::Protect
            || (other.manual && !other.remove)
            || crate::safety::is_safety(other)
        {
            Some("A remoção sobrepõe um elemento protegido")
        } else if r.kind == Kind::Value && other.kind == Kind::Unit {
            Some("O valor e a unidade têm caixas sobrepostas")
        } else {
            None
        }
    })
}
pub fn issue(page: &Page, index: usize) -> Option<&'static str> {
    let r = page.regions.get(index)?;
    if r.removal_requested && r.review_choice == Some(ReviewChoice::Pending) {
        return Some("A remoção solicitada aguarda confirmação");
    }
    if !r.remove {
        return None;
    }
    if r.blocks_export() {
        return Some("A leitura solicitada não tem tinta numérica confirmada");
    }
    conflict(page, index)
}
pub fn choice(page: &Page, index: usize, settings: &Settings) -> ReviewChoice {
    let r = &page.regions[index];
    if requested_issue(page, index, settings).is_some() {
        return ReviewChoice::Pending;
    }
    if r.review_choice == Some(ReviewChoice::Pending)
        || (r.kind == Kind::Value && !r.remove && !r.manual)
    {
        return ReviewChoice::Pending;
    }
    if crate::processing::removal_action(r, page, settings) != "preserved" {
        ReviewChoice::Remove
    } else {
        ReviewChoice::Keep
    }
}
pub fn requested_issue(page: &Page, index: usize, settings: &Settings) -> Option<&'static str> {
    let r = page.regions.get(index)?;
    let explicit = r.removal_requested || r.review_choice == Some(ReviewChoice::Remove);
    if (r.kind == Kind::Value && !settings.remove_values && !explicit)
        || (r.kind == Kind::Status && !settings.remove_dynamic_status && !explicit)
    {
        return None;
    }
    issue(page, index)
}
pub fn label(choice: ReviewChoice) -> &'static str {
    match choice {
        ReviewChoice::Keep => "= Mantido",
        ReviewChoice::Remove => "- A retirar",
        ReviewChoice::Pending => "? Revisar",
    }
}

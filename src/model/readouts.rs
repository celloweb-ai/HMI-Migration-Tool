//! Persistent readout links, OCR identity transfer and deterministic geometric pairing.
use super::{
    spatial::{expanded, Spatial},
    BoxN, Kind, Page, Region,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// A role is an explicit reviewer decision. Position alone cannot distinguish
/// the measured value from a setpoint on the same instrument.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadoutRole {
    #[default]
    Unspecified,
    #[serde(rename = "PV")]
    Pv,
    #[serde(rename = "SP")]
    Sp,
}
impl ReadoutRole {
    pub fn code(self) -> &'static str {
        match self {
            Self::Unspecified => "",
            Self::Pv => "PV",
            Self::Sp => "SP",
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ReadoutLink {
    #[serde(default)]
    pub role: ReadoutRole,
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
    pub role: ReadoutRole,
    pub value: usize,
    pub tag: Option<usize>,
    pub unit: Option<usize>,
}

pub(crate) fn unique(candidates: impl IntoIterator<Item = (usize, f32)>) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    let mut second = f32::INFINITY;
    for (index, score) in candidates {
        if best.is_none_or(|(_, old)| score < old) {
            second = best.map_or(second, |(_, old)| old);
            best = Some((index, score));
        } else {
            second = second.min(score);
        }
    }
    let (index, score) = best?;
    (second > score * 1.3 + 0.003).then_some(index)
}
#[cfg(test)]
thread_local! {pub(crate) static SCORES:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}

pub(crate) fn unit_score(v: &Region, u: &Region) -> Option<f32> {
    #[cfg(test)]
    SCORES.with(|n| n.set(n.get() + 1));
    let height = v.rect.h.max(u.rect.h);
    let dy = (v.rect.y + v.rect.h / 2. - u.rect.y - u.rect.h / 2.).abs();
    let gap = u.rect.x - v.effective_numeric_rect().x - v.effective_numeric_rect().w;
    (dy < height * 0.65 && gap >= -height * 0.2 && gap < height * 4.)
        .then_some(gap.max(0.) + dy * 2.)
}
pub(crate) fn rect_key(rect: BoxN) -> [u32; 4] {
    [rect.x, rect.y, rect.w, rect.h].map(|v| if v == 0. { 0 } else { v.to_bits() })
}
/// OCR cache UIDs belong to the recognition which produced them. Only
/// transfer an identity across passes when both sets prove one identical
/// glyph. Manual regions were already carried over by the merge.
pub(crate) fn preserve_linked_ids(previous: &[Region], links: &[ReadoutLink], next: &mut [Region]) {
    if links.is_empty() {
        return;
    }
    let reserved: std::collections::HashSet<_> = links
        .iter()
        .flat_map(|l| [l.value_uid, l.tag_uid, l.unit_uid])
        .flatten()
        .collect();
    let mut used = reserved.clone();
    used.extend(next.iter().map(|r| r.uid));
    for region in next
        .iter_mut()
        .filter(|r| !r.manual && reserved.contains(&r.uid))
    {
        loop {
            let uid = super::new_region_id();
            if used.insert(uid) {
                region.uid = uid;
                break;
            }
        }
    }
    let unique_boxes = |regions: &[Region]| {
        let mut map = HashMap::new();
        for (i, r) in regions.iter().enumerate() {
            map.entry((r.kind, rect_key(r.rect)))
                .and_modify(|entry| *entry = None)
                .or_insert(Some(i));
        }
        map
    };
    let current = unique_boxes(next);
    for (key, old) in unique_boxes(previous) {
        let (Some(before), Some(&Some(after))) = (old, current.get(&key)) else {
            continue;
        };
        let old = &previous[before];
        let new = &mut next[after];
        if reserved.contains(&old.uid) && !old.manual && !new.manual && old.text == new.text {
            new.uid = old.uid;
        }
    }
}

/// Keep unresolved reviewer decisions in the session and signal them
/// separately from pixel removal. Blank optional associations are valid.
pub(crate) fn unresolved_links(page: &Page) -> Vec<Option<usize>> {
    if page.readout_links.is_empty() {
        return Vec::new();
    }
    let ids: HashMap<_, _> = page
        .regions
        .iter()
        .enumerate()
        .map(|(i, r)| ((r.uid, r.kind), i))
        .collect();
    page.readout_links
        .iter()
        .filter_map(|link| {
            let value = link.value_uid?;
            let index = ids.get(&(value, Kind::Value)).copied();
            (index.is_none()
                || link
                    .tag_uid
                    .is_some_and(|uid| !ids.contains_key(&(uid, Kind::Tag)))
                || link
                    .unit_uid
                    .is_some_and(|uid| !ids.contains_key(&(uid, Kind::Unit))))
            .then_some(index)
        })
        .collect()
}

pub fn occurrences(page: &Page) -> Vec<Occurrence> {
    let regions = &page.regions;
    let values: Vec<_> = regions
        .iter()
        .enumerate()
        .filter(|(_, r)| r.kind == Kind::Value)
        .map(|(i, _)| i)
        .collect();
    let units = Spatial::new(
        regions
            .iter()
            .enumerate()
            .filter(|(_, r)| r.kind == Kind::Unit)
            .map(|(i, r)| (i, expanded(r.rect, 4. * r.rect.h, r.rect.h))),
    );
    let value_index = Spatial::new(values.iter().map(|&i| {
        (
            i,
            expanded(regions[i].rect, 4. * regions[i].rect.h, regions[i].rect.h),
        )
    }));
    let tags = Spatial::new(
        regions
            .iter()
            .enumerate()
            .filter(|(_, r)| r.kind == Kind::Tag)
            .map(|(i, r)| {
                (
                    i,
                    expanded(r.rect, 6. * r.rect.h + r.rect.w * 0.25, 5. * r.rect.h),
                )
            }),
    );
    let ids: HashMap<_, _> = regions
        .iter()
        .enumerate()
        .map(|(i, r)| (r.uid, i))
        .collect();
    let mut rectangles: HashMap<_, Vec<usize>> = HashMap::new();
    for (i, r) in regions.iter().enumerate() {
        rectangles
            .entry((r.kind, rect_key(r.rect)))
            .or_default()
            .push(i);
    }
    let resolve = |uid: Option<u64>, rect: Option<BoxN>, kind: Kind| -> Option<usize> {
        if let Some(uid) = uid {
            return ids.get(&uid).copied().filter(|&i| regions[i].kind == kind);
        }
        let found = rectangles.get(&(kind, rect_key(rect?)))?;
        (found.len() == 1).then(|| found[0])
    };
    let mut manual = HashMap::new();
    let mut reserved = HashMap::new();
    let mut unresolved = std::collections::HashSet::new();
    for link in &page.readout_links {
        if let Some(value) = resolve(link.value_uid, Some(link.value), Kind::Value) {
            let unit = resolve(link.unit_uid, link.unit, Kind::Unit);
            if let Some(unit) = unit {
                reserved.insert(unit, value);
            }
            manual.insert(
                value,
                Occurrence {
                    role: link.role,
                    value,
                    tag: resolve(link.tag_uid, link.tag, Kind::Tag),
                    unit,
                },
            );
        } else if link.value_uid.is_some() {
            unresolved.insert(rect_key(link.value));
        }
    }
    let mut reverse = HashMap::new();
    values
        .into_iter()
        .map(|index| {
            if let Some(link) = manual.get(&index) {
                return link.clone();
            }
            let v = &regions[index];
            // An unresolved manual value must not fall through to proximity.
            if unresolved.contains(&rect_key(v.rect)) {
                return Occurrence {
                    role: ReadoutRole::default(),
                    value: index,
                    tag: None,
                    unit: None,
                };
            }
            let unit = units
                .query(expanded(v.rect, 4. * v.rect.h, v.rect.h))
                .and_then(|candidates| {
                    unique(
                        candidates
                            .into_iter()
                            .filter(|i| reserved.get(i).is_none_or(|&owner| owner == index))
                            .filter_map(|i| unit_score(v, &regions[i]).map(|score| (i, score))),
                    )
                })
                .filter(|&unit| {
                    let best = reverse.entry(unit).or_insert_with(|| {
                        value_index
                            .query(expanded(
                                regions[unit].rect,
                                4. * regions[unit].rect.h,
                                regions[unit].rect.h,
                            ))
                            .and_then(|items| {
                                unique(items.into_iter().filter_map(|i| {
                                    unit_score(&regions[i], &regions[unit]).map(|score| (i, score))
                                }))
                            })
                    });
                    *best == Some(index)
                });
            let tag = tags
                .query(expanded(
                    v.rect,
                    6. * v.rect.h + v.rect.w * 0.25,
                    5. * v.rect.h,
                ))
                .and_then(|items| {
                    unique(items.into_iter().filter_map(|i| {
                        #[cfg(test)]
                        SCORES.with(|n| n.set(n.get() + 1));
                        let t = &regions[i];
                        let h = t.rect.h.max(v.rect.h);
                        let dy = v.rect.y - t.rect.y;
                        let dx = (v.rect.x + v.rect.w / 2. - t.rect.x - t.rect.w / 2.).abs();
                        let same_row = dy.abs() < h * 0.8 && t.rect.x <= v.rect.x;
                        let above = dy >= 0. && dy < h * 5. && dx < (v.rect.w + t.rect.w) * 0.75;
                        ((same_row && v.rect.x - t.rect.x - t.rect.w < h * 6.) || above)
                            .then_some((i, dx + dy.abs() * 1.5))
                    }))
                });
            Occurrence {
                role: ReadoutRole::default(),
                value: index,
                tag,
                unit,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::seals::SealPolicy;
    use serde_json::json;

    #[test]
    fn readout_links_and_seal_policies_keep_the_session_wire_format() {
        let legacy = json!({
            "value": {"x":0.25, "y":0.5, "w":0.125, "h":0.0625},
            "tag": null,
            "unit": null
        });
        let mut link: ReadoutLink = serde_json::from_value(legacy.clone()).unwrap();
        assert_eq!(link.role, ReadoutRole::Unspecified);
        assert_eq!(
            (link.value_uid, link.tag_uid, link.unit_uid),
            (None, None, None)
        );
        for (role, code) in [
            (ReadoutRole::Unspecified, "Unspecified"),
            (ReadoutRole::Pv, "PV"),
            (ReadoutRole::Sp, "SP"),
        ] {
            link.role = role;
            let mut expected = legacy.clone();
            expected["role"] = json!(code);
            assert_eq!(serde_json::to_value(&link).unwrap(), expected);
            assert_eq!(
                serde_json::from_value::<ReadoutLink>(expected).unwrap(),
                link
            );
        }
        for (policy, name) in [
            (SealPolicy::Preserve, "Preserve"),
            (SealPolicy::Neutralize, "Neutralize"),
        ] {
            assert_eq!(serde_json::to_value(policy).unwrap(), json!(name));
            assert_eq!(
                serde_json::from_value::<SealPolicy>(json!(name)).unwrap(),
                policy
            );
        }
    }
}

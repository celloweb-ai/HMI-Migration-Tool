use super::*;
fn region(kind: Kind, rect: BoxN) -> Region {
    Region {
        kind,
        rect,
        text: kind.name().into(),
        uid: crate::model::new_region_id(),
        manual: false,
        remove: kind == Kind::Value,
        numeric_only: kind == Kind::Value,
        number_bbox: (kind == Kind::Value).then_some(rect),
        confidence: Some(1.),
        independently_confirmed: true,
        removal_requested: false,
        review_choice: None,
    }
}
fn linked_page(manual_value: bool) -> Page {
    let mut page = Page::new(
        0,
        "links".into(),
        crate::model::Source::Image("unused".into()),
    );
    for (kind, text, x) in [
        (Kind::Tag, "PT-200", 0.1),
        (Kind::Value, "12", 0.2),
        (Kind::Unit, "bar", 0.3),
    ] {
        let mut r = region(
            kind,
            BoxN {
                x,
                y: 0.2,
                w: 0.09,
                h: 0.05,
            },
        );
        r.text = text.into();
        r.manual = manual_value && kind == Kind::Value;
        page.regions.push(r);
    }
    let [tag, value, unit] = [&page.regions[0], &page.regions[1], &page.regions[2]];
    page.readout_links.push(ReadoutLink {
        role: ReadoutRole::Sp,
        value_uid: Some(value.uid),
        value: value.rect,
        tag_uid: Some(tag.uid),
        tag: Some(tag.rect),
        unit_uid: Some(unit.uid),
        unit: Some(unit.rect),
    });
    page
}

fn reread(page: &Page) -> Vec<Region> {
    page.regions
        .iter()
        .cloned()
        .map(|mut r| {
            r.uid = crate::model::new_region_id();
            r.manual = false;
            r
        })
        .collect()
}

#[test]
fn repeated_ocr_retains_unique_links_roles_and_deliberately_empty_associations() {
    for manual in [true, false] {
        let mut page = linked_page(manual);
        let before = page.readout_links[0].clone();
        for empty in [false, true] {
            if empty {
                page.readout_links[0].unit = None;
                page.readout_links[0].unit_uid = None;
            }
            let mut fresh = reread(&page);
            fresh.reverse();
            page.replace_ocr_regions(fresh);
            assert!(unresolved_links(&page).is_empty());
            let rows = crate::export::tags(&page);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].role, ReadoutRole::Sp);
            assert_eq!(rows[0].tag_uid, before.tag_uid.unwrap());
            assert_eq!(rows[0].value_uid, before.value_uid);
            assert_eq!(rows[0].unit_uid, if empty { None } else { before.unit_uid });
        }
    }
}

#[test]
fn repeated_ocr_never_guesses_or_reuses_cache_ids_for_uncertain_links() {
    for case in ["duplicate", "moved", "changed", "absent", "old duplicate"] {
        let mut page = linked_page(true);
        let link = page.readout_links[0].clone();
        let mut fresh = reread(&page);
        fresh[0].uid = link.tag_uid.unwrap();
        match case {
            "duplicate" => fresh.push(reread(&page).remove(0)),
            "moved" => fresh[0].rect.y += 0.1,
            "changed" => fresh[0].text = "PT-201".into(),
            "old duplicate" => page.regions.push(reread(&page).remove(0)),
            _ => {
                fresh.remove(0);
            }
        }
        page.replace_ocr_regions(fresh);
        let o = occurrences(&page).remove(0);
        assert_eq!(o.tag, None, "{case}");
        assert_eq!(o.role, ReadoutRole::Sp);
        assert_eq!(page.regions[o.unit.unwrap()].uid, link.unit_uid.unwrap());
        assert_eq!(page.readout_links, vec![link]);
        assert_eq!(unresolved_links(&page), vec![Some(o.value)]);
    }
}

#[test]
fn repeated_ocr_never_assigns_a_duplicate_value_to_a_nearby_tag() {
    let mut page = linked_page(false);
    let mut fresh = reread(&page);
    fresh.push(reread(&page).remove(1));
    page.replace_ocr_regions(fresh);
    assert_eq!(unresolved_links(&page), vec![None]);
    assert!(occurrences(&page)
        .iter()
        .all(|o| o.tag.is_none() && o.unit.is_none()));
    assert_eq!(page.readout_links[0].role, ReadoutRole::Sp);
}

#[test]
fn a19_occurrence_index_matches_exhaustive_units_and_scales_with_local_candidates() {
    let mut page = Page::new(
        0,
        "grid".into(),
        crate::model::Source::Image("unused".into()),
    );
    for row in 0..50 {
        for col in 0..20 {
            let x = 0.015 + col as f32 * 0.048;
            let y = 0.02 + row as f32 * 0.019;
            page.regions.push(region(
                Kind::Tag,
                BoxN {
                    x,
                    y: y - 0.004,
                    w: 0.019,
                    h: 0.002,
                },
            ));
            page.regions.push(region(
                Kind::Value,
                BoxN {
                    x,
                    y,
                    w: 0.011,
                    h: 0.003,
                },
            ));
            page.regions.push(region(
                Kind::Unit,
                BoxN {
                    x: x + 0.012,
                    y,
                    w: 0.01,
                    h: 0.003,
                },
            ));
        }
    }
    SCORES.with(|n| n.set(0));
    let result = occurrences(&page);
    let scores = SCORES.with(|n| n.get());
    assert_eq!(result.len(), 1000);
    assert!(
        scores < 100_000,
        "scored {scores} candidates for 1000 readings"
    );
    for o in result {
        let exhaustive = unique(
            page.regions
                .iter()
                .enumerate()
                .filter(|(_, r)| r.kind == Kind::Unit)
                .filter_map(|(i, u)| unit_score(&page.regions[o.value], u).map(|s| (i, s))),
        );
        assert_eq!(o.unit, exhaustive);
        assert_eq!(o.unit, Some(o.value + 1));
        assert_eq!(o.tag, Some(o.value - 1));
    }
}
#[test]
fn a19_extreme_overlap_is_conservatively_rejected_instead_of_selecting_an_arbitrary_target() {
    let r = BoxN {
        x: 0.1,
        y: 0.1,
        w: 0.1,
        h: 0.1,
    };
    let index = Spatial::new((0..5000).map(|i| (i, r)));
    assert!(index.query(r).is_none());
}

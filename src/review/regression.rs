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

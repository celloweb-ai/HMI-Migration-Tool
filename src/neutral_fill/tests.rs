use super::*;
use crate::model::{BoxN, Page, Source};
use image::{Luma, Rgb};

fn fixture() -> (RgbImage, GrayImage) {
    let mut source = RgbImage::from_pixel(128, 128, Rgb([192; 3]));
    for y in 29..51 {
        for x in 39..61 {
            source.put_pixel(x, y, Rgb([0; 3]));
        }
    }
    for y in 30..50 {
        for x in 40..60 {
            source.put_pixel(x, y, Rgb([128; 3]));
        }
    }
    (source, GrayImage::new(128, 128))
}

#[test]
fn embedded_weights_match_the_pinned_asset_and_manifest() {
    assert_eq!(format!("{:x}", Sha256::digest(MODEL)), MODEL_SHA256);
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../../assets/models/neutral_fill_v12.json")).unwrap();
    assert_eq!(manifest["bundled_sha256"], MODEL_SHA256);
    assert_eq!(manifest["threshold"], THRESHOLD);
    assert_eq!(manifest["computational_graph_unchanged"], true);
}

#[test]
fn source_component_core_and_rim_match_the_validated_policy() {
    let (source, protected) = fixture();
    let candidates = controller::candidates(&source, &source, &protected).unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].bounds, [40, 30, 20, 20]);
    assert_eq!(candidates[0].core.len(), 16 * 16);
    let mut current = source.clone();
    let report = apply_candidates(&mut current, &candidates, |_| Ok((0.99, false))).unwrap();
    assert_eq!(report.changed_pixels, 18 * 18);
    for y in 0..128 {
        for x in 0..128 {
            let expected = if (41..59).contains(&x) && (31..49).contains(&y) {
                Rgb([192; 3])
            } else {
                *source.get_pixel(x, y)
            };
            assert_eq!(*current.get_pixel(x, y), expected);
        }
    }
}

#[test]
fn protection_and_already_clean_pixels_are_vetoed_before_inference() {
    let (source, mut protected) = fixture();
    protected.put_pixel(40, 30, Luma([1]));
    assert!(controller::candidates(&source, &source, &protected)
        .unwrap()
        .is_empty());
    protected.put_pixel(40, 30, Luma([0]));
    let current = RgbImage::from_pixel(128, 128, Rgb([192; 3]));
    assert!(controller::candidates(&source, &current, &protected)
        .unwrap()
        .is_empty());
}

#[test]
fn text_veto_includes_pending_numeric_text_and_real_crop_offsets() {
    let mut page = Page::new(0, "sample".into(), Source::Image("unused.png".into()));
    page.regions.push(crate::model::Region {
        text: "12".into(),
        rect: BoxN {
            x: 44. / 256.,
            y: 38. / 128.,
            w: 20. / 256.,
            h: 20. / 128.,
        },
        uid: crate::model::new_region_id(),
        kind: crate::model::Kind::Value,
        remove: false,
        manual: false,
        numeric_only: true,
        number_bbox: None,
        confidence: Some(0.9),
        independently_confirmed: false,
        removal_requested: false,
        review_choice: None,
    });
    let geometry =
        crate::image_geometry::ImageGeometry::new((256, 128), (12, 8, 128, 96), 0., (3072, 1806));
    let mut mask = GrayImage::new(128, 96);
    controller::protect_text(&mut mask, &page, &geometry).unwrap();
    assert!(mask.get_pixel(32, 30)[0] > 0);
    assert!(mask.get_pixel(51, 49)[0] > 0);
    assert_eq!(mask.get_pixel(5, 5)[0], 0);
}

#[test]
fn patches_use_neutral_padding_and_preserve_native_coordinates() {
    let source = RgbImage::from_pixel(20, 20, Rgb([70, 80, 90]));
    let patch = controller::patch(&source, [0, 0, 4, 4]);
    for channel in 0..3 {
        assert_eq!(patch[channel * PATCH * PATCH], 192.0_f32 / 255.);
        assert_eq!(
            patch[channel * PATCH * PATCH + 96 * PATCH + 96],
            f32::from(source.get_pixel(2, 2)[channel]) / 255.
        );
    }
}

#[test]
fn centered_heading_protects_both_positions_without_hiding_the_process_canvas() {
    let page = Page::new(0, "heading".into(), Source::Image("unused.png".into()));
    let mut geometry =
        crate::image_geometry::ImageGeometry::new((256, 128), (0, 0, 256, 128), 0., (3072, 1806));
    geometry.title_relocation = Some((
        BoxN {
            x: 10. / 256.,
            y: 20. / 128.,
            w: 14. / 256.,
            h: 24. / 128.,
        },
        110. / 256.,
    ));
    let mut source = RgbImage::from_pixel(256, 128, Rgb([192; 3]));
    for top in [20, 70] {
        for y in top..top + 24 {
            for x in 120..134 {
                source.put_pixel(x, y, Rgb([135; 3]));
            }
        }
    }
    let mut protected = GrayImage::new(256, 128);
    assert_eq!(
        controller::candidates(&source, &source, &protected)
            .unwrap()
            .len(),
        2
    );
    controller::protect_text(&mut protected, &page, &geometry).unwrap();
    assert!(protected.get_pixel(12, 24)[0] > 0);
    assert!(protected.get_pixel(122, 24)[0] > 0);
    assert_eq!(protected.get_pixel(122, 80)[0], 0);
    let candidates = controller::candidates(&source, &source, &protected).unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].bounds, [120, 70, 14, 24]);
}

#[test]
fn uncertain_or_malformed_outputs_never_modify_the_image() {
    let (source, protected) = fixture();
    let candidates = controller::candidates(&source, &source, &protected).unwrap();
    let mut current = source.clone();
    assert_eq!(
        apply_candidates(&mut current, &candidates, |_| Ok((0.9499, false)))
            .unwrap()
            .changed_pixels,
        0
    );
    assert_eq!(source, current);
    for bad in [f64::NAN, f64::INFINITY, -0.1, 1.1] {
        assert!(apply_candidates(&mut current, &candidates, |_| Ok((bad, false))).is_err());
        assert_eq!(source, current);
    }
    let mut probability = vec![0.99; PATCH * PATCH];
    probability[0] = f32::NAN;
    assert!(engine::probability_score(&probability, &candidates[0].core).is_err());
    assert!(engine::probability_score(&probability[..100], &candidates[0].core).is_err());
}

#[test]
fn a_later_inference_failure_discards_the_entire_edit_plan() {
    let (mut source, protected) = fixture();
    for y in 70..90 {
        for x in 80..100 {
            source.put_pixel(x, y, Rgb([128; 3]));
        }
    }
    let candidates = controller::candidates(&source, &source, &protected).unwrap();
    assert_eq!(candidates.len(), 2);
    let mut calls = 0;
    let mut current = source.clone();
    let result = apply_candidates(&mut current, &candidates, |_| {
        calls += 1;
        if calls == 1 {
            Ok((0.99, false))
        } else {
            anyhow::bail!("test runtime failure")
        }
    });
    assert!(result.is_err());
    assert_eq!(current, source);
}

#[test]
fn diagonal_connectivity_and_inner_holes_keep_the_source_structure() {
    let mut source = RgbImage::from_pixel(128, 128, Rgb([192; 3]));
    for (left, top) in [(40, 40), (48, 48)] {
        for y in top..top + 8 {
            for x in left..left + 8 {
                source.put_pixel(x, y, Rgb([128; 3]));
            }
        }
    }
    let candidates = controller::candidates(&source, &source, &GrayImage::new(128, 128)).unwrap();
    assert_eq!(
        candidates.len(),
        1,
        "Components must use eight-connectivity"
    );
    assert_eq!(candidates[0].core.len(), 32);
    let (mut source, protected) = fixture();
    for y in 38..42 {
        for x in 48..52 {
            source.put_pixel(x, y, Rgb([0; 3]));
        }
    }
    let candidates = controller::candidates(&source, &source, &protected).unwrap();
    let mut current = source.clone();
    let report = apply_candidates(&mut current, &candidates, |_| Ok((0.99, false))).unwrap();
    assert_eq!(report.changed_pixels, 18 * 18 - 6 * 6);
    for (before, after) in source.pixels().zip(current.pixels()) {
        if before[0] == 0 {
            assert_eq!(before, after);
        }
    }
}

fn repeated_components(count: usize) -> (RgbImage, GrayImage) {
    let mut source = RgbImage::from_pixel(420, 8 + count.div_ceil(17) as u32 * 24, Rgb([192; 3]));
    for n in 0..count {
        let left = 4 + (n % 17) as u32 * 24;
        let top = 4 + (n / 17) as u32 * 24;
        for y in top..top + 20 {
            for x in left..left + 20 {
                source.put_pixel(x, y, Rgb([128; 3]));
            }
        }
    }
    let protected = GrayImage::new(source.width(), source.height());
    (source, protected)
}

fn apply_stream(
    source: &RgbImage,
    current: &mut RgbImage,
    protected: &GrayImage,
    mut score: impl FnMut(&controller::Candidate) -> Result<(f64, bool)>,
) -> Result<Report> {
    let mut plan = EditPlan::default();
    controller::visit_candidates(source, current, protected, |candidate| {
        plan.examine(candidate, &mut score)
    })?;
    Ok(plan.apply(current))
}

#[test]
fn rejected_stream_at_the_work_limit_preserves_pixels_and_cache_accounting() {
    let (source, protected) = repeated_components(MAX_PROPOSALS);
    let mut current = source.clone();
    let mut calls: usize = 0;
    let report = apply_stream(&source, &mut current, &protected, |_| {
        calls += 1;
        Ok((THRESHOLD - f64::EPSILON, calls.is_multiple_of(2)))
    })
    .unwrap();
    assert_eq!(calls, MAX_PROPOSALS);
    assert_eq!(report.eligible, MAX_PROPOSALS);
    assert_eq!(report.inferences, MAX_PROPOSALS / 2);
    assert_eq!(report.cache_hits, MAX_PROPOSALS / 2);
    assert_eq!(report.changed_pixels, 0);
    assert_eq!(current, source);
}

#[test]
fn a_cached_threshold_score_after_many_rejections_keeps_only_the_approved_edit() {
    let count = MAX_PLAN_REGIONS + 2;
    let (source, protected) = repeated_components(count);
    let mut current = source.clone();
    let mut calls = 0;
    let report = apply_stream(&source, &mut current, &protected, |_| {
        calls += 1;
        Ok(if calls == count {
            (THRESHOLD, true)
        } else {
            (THRESHOLD - f64::EPSILON, false)
        })
    })
    .unwrap();
    assert_eq!(report.eligible, count);
    assert_eq!(report.inferences, count - 1);
    assert_eq!(report.cache_hits, 1);
    assert_eq!(report.changed_pixels, 18 * 18);
    let (left, top) = (
        4 + ((count - 1) % 17) as u32 * 24,
        4 + ((count - 1) / 17) as u32 * 24,
    );
    for (x, y, before) in source.enumerate_pixels() {
        assert_eq!(
            current.get_pixel(x, y).0,
            if (left + 1..left + 19).contains(&x) && (top + 1..top + 19).contains(&y) {
                [192; 3]
            } else {
                before.0
            }
        );
    }
}

#[test]
fn work_limit_stops_before_the_1025th_score_and_discards_prior_approvals() {
    let (source, protected) = repeated_components(MAX_PROPOSALS + 1);
    let mut current = source.clone();
    let mut calls = 0;
    let error = apply_stream(&source, &mut current, &protected, |_| {
        calls += 1;
        Ok((if calls == 1 { THRESHOLD } else { 0. }, false))
    })
    .unwrap_err();
    assert!(error.to_string().contains("limite de propostas"));
    assert_eq!(calls, MAX_PROPOSALS);
    assert_eq!(current, source);
}

#[test]
fn approved_plan_accepts_256_regions_and_rolls_back_the_257th() {
    for count in [MAX_PLAN_REGIONS, MAX_PLAN_REGIONS + 1, 260] {
        let (source, protected) = repeated_components(count);
        let mut current = source.clone();
        let mut calls = 0;
        let result = apply_stream(&source, &mut current, &protected, |_| {
            calls += 1;
            Ok((THRESHOLD, false))
        });
        assert_eq!(calls, count.min(MAX_PLAN_REGIONS + 1));
        if count == MAX_PLAN_REGIONS {
            let report = result.unwrap();
            assert_eq!(report.changed_pixels, MAX_PLAN_REGIONS * 18 * 18);
            assert_eq!(report.eligible, MAX_PLAN_REGIONS);
            assert_eq!(report.inferences, MAX_PLAN_REGIONS);
            assert_eq!(
                source
                    .pixels()
                    .zip(current.pixels())
                    .filter(|(before, after)| before != after)
                    .count(),
                report.changed_pixels
            );
        } else {
            let error = result.unwrap_err();
            assert!(error
                .to_string()
                .contains("regiões de preenchimento aprovadas"));
            assert_eq!(current, source);
        }
    }
}

#[test]
fn late_error_or_nan_after_many_rejections_discards_the_entire_plan() {
    let count = MAX_PLAN_REGIONS + 8;
    let (source, protected) = repeated_components(count);
    for malformed_output in [false, true] {
        let mut current = source.clone();
        let mut calls = 0;
        let result = apply_stream(&source, &mut current, &protected, |_| {
            calls += 1;
            if calls == count {
                if malformed_output {
                    return Ok((f64::NAN, false));
                }
                anyhow::bail!("late inference failure");
            }
            Ok((if calls == 1 { THRESHOLD } else { 0. }, false))
        });
        assert!(result.is_err());
        assert_eq!(calls, count);
        assert_eq!(current, source);
    }
}

#[test]
fn editable_storage_budget_is_checked_before_retaining_or_applying_a_plan() {
    let (source, _) = fixture();
    let mut current = source.clone();
    let candidate = controller::Candidate {
        bounds: [40, 30, 20, 20],
        core: vec![0; 4],
        editable: vec![0; MAX_PLAN_PIXELS + 1],
        fill: [192; 3],
    };
    let error =
        apply_candidates(&mut current, &[candidate], |_| Ok((THRESHOLD, false))).unwrap_err();
    assert!(error.to_string().contains("limite de memória"));
    assert_eq!(current, source);
}

#[test]
fn scan_unchanged_grid_strokes_are_never_fill_proposals() {
    let mut source = RgbImage::from_pixel(550, 420, Rgb([192; 3]));
    for y in 30..378 {
        for x in 20..27 {
            source.put_pixel(x, y, Rgb([95; 3]));
        }
    }
    for y in 100..106 {
        for x in 80..524 {
            source.put_pixel(x, y, Rgb([95; 3]));
        }
    }
    let mask = GrayImage::new(550, 420);
    controller::visit_candidates(&source, &source, &mask, |_| panic!("structural stroke")).unwrap();
    let mut changed = source.clone();
    changed.put_pixel(21, 50, Rgb([192; 3]));
    assert!(controller::visit_candidates(&source, &changed, &mask, |_| Ok(())).is_err());
    source.put_pixel(80, 102, Rgb([192; 3]));
    assert!(controller::visit_candidates(&source, &source, &mask, |_| Ok(())).is_err());
}

#[test]
fn rule_tick_and_corner_must_be_regular_unchanged_and_reported() {
    let mut source = RgbImage::from_pixel(300, 80, Rgb([192; 3]));
    let mask = GrayImage::new(300, 80);
    for x in 20..280 {
        for y in 20..26 {
            if x >= 23 || y >= 23 {
                source.put_pixel(x, y, Rgb([95; 3]));
            }
            source.put_pixel(x, y + 30, Rgb([95; 3]));
        }
    }
    for x in 96..99 {
        for y in 56..63 {
            source.put_pixel(x, y, Rgb([95; 3]));
        }
    }
    let obs = controller::visit_candidates(&source, &source, &mask, |_| panic!()).unwrap();
    assert_eq!(obs.intact_rules, [[20, 20, 260, 6], [20, 50, 260, 13]]);
    for (x, y) in [(96, 59), (95, 52), (25, 20), (150, 25), (20, 54), (279, 51)] {
        let mut broken = source.clone();
        broken.put_pixel(x, y, Rgb([192; 3]));
        assert!(controller::visit_candidates(&broken, &broken, &mask, |_| Ok(())).is_err());
    }
}

#[test]
fn cleared_bar_requires_intact_rails_and_a_complete_uniform_surface() {
    let mut source = RgbImage::from_pixel(80, 260, Rgb([192; 3]));
    let mask = GrayImage::new(80, 260);
    for y in 10..250 {
        for x in 19..41 {
            source.put_pixel(
                x,
                y,
                if x == 19 || x == 40 {
                    Rgb([0; 3])
                } else {
                    Rgb([128; 3])
                },
            );
        }
    }
    let mut current = source.clone();
    for y in 10..250 {
        for x in 20..40 {
            current.put_pixel(x, y, Rgb([210; 3]));
        }
    }
    let check = |img: &RgbImage| controller::visit_candidates(&source, img, &mask, |_| panic!());
    assert_eq!(
        check(&current).unwrap().neutralized_bars,
        [[20, 10, 20, 240]]
    );
    assert!(check(&source).is_err());
    for (x, tone) in [(30, 128), (30, 212), (19, 210), (40, 210)] {
        let mut broken = current.clone();
        broken.put_pixel(x, 60, Rgb([tone; 3]));
        assert!(check(&broken).is_err());
    }
}

#[test]
fn step_reference_requires_an_intact_arrow_bevel_and_printed_number() {
    let mut source = RgbImage::from_pixel(330, 240, Rgb([192; 3]));
    for y in 20..110 {
        let r = match y {
            80..88 => 12,
            88..102 => 6,
            _ => 2,
        };
        for x in 162 - r..162 + r {
            source.put_pixel(x, y, Rgb([95; 3]));
        }
    }
    for y in 120..=220 {
        for x in 12..=312 {
            let shade = if x == 312 || y == 220 {
                48
            } else if x < 15 || y < 123 {
                144
            } else if (153..187).contains(&y)
                && ((147..153).contains(&x)
                    || ((165..180).contains(&x)
                        && (!(170..175).contains(&x) || !(158..182).contains(&y))))
            {
                0
            } else {
                128
            };
            source.put_pixel(x, y, Rgb([shade; 3]));
        }
    }
    let mut current = source.clone();
    for pixel in current.pixels_mut() {
        if pixel.0 == [128; 3] {
            *pixel = Rgb([192; 3]);
        }
    }
    let mask = GrayImage::new(330, 240);
    let check = |image: &RgbImage| controller::visit_candidates(&source, image, &mask, |_| Ok(()));
    assert_eq!(
        check(&current).unwrap().static_symbols,
        [[12, 120, 300, 100]]
    );
    assert!(check(&source).is_err());
    for (x, y) in [(162, 84), (12, 122), (31, 220), (149, 154)] {
        let mut broken = current.clone();
        broken.put_pixel(x, y, Rgb([192; 3]));
        assert!(check(&broken).is_err());
    }
    for y in 20..110 {
        for x in 150..174 {
            source.put_pixel(x, y, Rgb([192; 3]));
            current.put_pixel(x, y, Rgb([192; 3]));
        }
    }
    assert!(controller::visit_candidates(&source, &current, &mask, |_| Ok(())).is_err());
}

#[test]
fn oversized_enclosed_fill_blocks_approval_unless_protected() {
    let mut source = RgbImage::from_pixel(140, 80, Rgb([240; 3]));
    for y in 10..70 {
        for x in 10..130 {
            source.put_pixel(x, y, Rgb([128; 3]));
        }
    }
    let mut mask = GrayImage::new(140, 80);
    let error = controller::visit_candidates(&source, &source, &mask, |_| Ok(())).unwrap_err();
    assert!(error.to_string().contains("120 × 60"));
    mask.put_pixel(100, 60, Luma([255]));
    controller::visit_candidates(&source, &source, &mask, |_| panic!()).unwrap();
}

#[test]
fn process_rule_with_longer_branch_preserves_every_junction_pixel() {
    let mut src = RgbImage::from_pixel(610, 60, Rgb([192; 3]));
    let mask = GrayImage::new(610, 60);
    for x in 16..594 {
        for y in 14..31 {
            if y >= 24 || (317..320).contains(&x) {
                src.put_pixel(x, y, Rgb([95; 3]));
            }
        }
    }
    let proof = controller::visit_candidates(&src, &src, &mask, |_| panic!()).unwrap();
    assert_eq!(proof.intact_rules, [[16, 14, 578, 17]]);
    let mut broken = src.clone();
    broken.put_pixel(318, 23, Rgb([192; 3]));
    assert!(controller::visit_candidates(&src, &broken, &mask, |_| Ok(())).is_err());
    assert!(controller::visit_candidates(&broken, &broken, &mask, |_| Ok(())).is_err());
}

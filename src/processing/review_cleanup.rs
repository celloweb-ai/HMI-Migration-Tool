//! Inspect surviving components in native pixels before palette conversion.
//! An output-space box is never itself permission to erase its contents.
use super::*;
use crate::experion_theme::{PixelFinding, QaGateReport};
use sha2::{Digest, Sha256};

const NAMES: [&str; 6] = [
    "pixels vermelhos residuais",
    "pixels amarelos residuais",
    "pixels ciano residuais",
    "pixels magenta residuais",
    "pixels verdes residuais",
    "pixels azuis residuais",
];
// At most 8 MiB for the active flood-fill queue. The eligibility mask
// costs one bit per source pixel, independent of the number of alarms.
const MAX_COMPONENT: usize = 1 << 20;
const MAX_PLAN_PIXELS: usize = MAX_COMPONENT * 4;
#[derive(Clone, Copy)]
struct Limits {
    component: usize,
    plan_pixels: usize,
    findings: usize,
}
const LIMITS: Limits = Limits {
    component: MAX_COMPONENT,
    plan_pixels: MAX_PLAN_PIXELS,
    findings: 1000,
};
struct Edit {
    pixels: Vec<(u32, u32)>,
    surface: [u8; 3],
}

#[derive(Default)]
pub(super) struct Evidence {
    counts: [usize; 6],
    findings: Vec<PixelFinding>,
    pub lost_segments: Vec<BoxN>,
    pub limited: bool,
}

impl Evidence {
    pub(super) fn report(&self, qa: &mut QaGateReport) {
        qa.red_pixels = qa.red_pixels.max(self.counts[0]);
        qa.yellow_pixels = qa.yellow_pixels.max(self.counts[1]);
        qa.cyan_pixels = qa.cyan_pixels.max(self.counts[2]);
        qa.magenta_pixels = qa.magenta_pixels.max(self.counts[3]);
        for (reason, count) in NAMES.into_iter().zip(self.counts) {
            if count > 0 && !qa.reasons.iter().any(|r| r.starts_with(reason)) {
                qa.reasons.push(format!("{reason}: {count}"));
            }
        }
        qa.pixel_findings.extend_from_slice(&self.findings);
        if !self.lost_segments.is_empty() {
            let reason = "trechos de linha interrompidos após a limpeza";
            qa.reasons
                .push(format!("{reason}: {}", self.lost_segments.len()));
            qa.pixel_findings
                .extend(self.lost_segments.iter().map(|&rect| PixelFinding {
                    rect,
                    reason: reason.into(),
                    pixels: 0,
                    component: None,
                }));
        }
    }
}

fn color([r, g, b]: [u8; 3]) -> Option<usize> {
    if crate::experion_theme::is_residual_magenta([r, g, b]) {
        Some(3)
    } else if crate::cv::is_red([r, g, b]) {
        Some(0)
    } else if r > 160 && g > 130 && b < 95 {
        Some(1)
    } else if g > 100 && b > 100 && r < 90 && g > r.saturating_add(25) {
        Some(2)
    } else if g > 100 && g > r.saturating_add(45) && g > b.saturating_add(25) {
        Some(4)
    } else if b > 120 && b > r.saturating_add(45) && b > g.saturating_add(25) {
        Some(5)
    } else {
        None
    }
}

pub(super) fn audit(
    image: &mut RgbImage,
    page: &Page,
    requests: &[crate::model::PixelCleanup],
    semantic: &image::GrayImage,
    geometry: &ImageGeometry,
) -> Evidence {
    audit_with_limits(image, page, requests, semantic, geometry, LIMITS)
}

fn audit_with_limits(
    image: &mut RgbImage,
    page: &Page,
    requests: &[crate::model::PixelCleanup],
    semantic: &image::GrayImage,
    geometry: &ImageGeometry,
    limits: Limits,
) -> Evidence {
    let (w, h) = image.dimensions();
    let mut result = Evidence::default();
    // Discovery, identity, permissions and all quotas must succeed before
    // applying even the first reviewed component. One late oversized residue
    // must not leave an earlier requested removal partially committed.
    let mut edits = Vec::<Edit>::new();
    let mut planned_pixels = 0usize;
    let background = dominant(image);
    // Collect eligible pixels once. The previous sparse map exhausted its
    // page-wide budget before reviewing even the first dense component.
    let width = w as usize;
    let mut pending = vec![0_u64; (width * h as usize).div_ceil(64)];
    for (x, y, p) in image.enumerate_pixels() {
        if color(p.0).is_some()
            && semantic.get_pixel(x, y)[0] == 0
            && color_dist(p.0, background) > 12.
        {
            let n = y as usize * width + x as usize;
            pending[n / 64] |= 1 << (n % 64);
        }
    }
    if pending.iter().all(|word| *word == 0) {
        return result;
    }
    let protected: Vec<_> = page
        .regions
        .iter()
        .filter(|r| {
            matches!(
                r.kind,
                Kind::Protect | Kind::Tag | Kind::Label | Kind::Unit | Kind::Interlock
            ) || crate::safety::preserved_alarm_limit(r)
                || r.manual && !r.remove
        })
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .map(|r| r.to_pixel_rect(w, h))
        .collect();
    let mut identity = Sha256::new();
    identity.update(crate::versions::RENDER_PIPELINE.to_le_bytes());
    identity.update(serde_json::to_vec(geometry).expect("validated geometry"));
    let scale = crate::cv::Scale::for_page(w as usize, h as usize, page);
    let max_compact = scale.pixels(112.);
    let min_compact = scale.pixels(4.);
    let explicit: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || r.manual && !r.remove)
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .map(|r| r.to_pixel_rect(w, h))
        .collect();
    let mut word = 0;
    let mut component = Vec::new();
    let mut queue = std::collections::VecDeque::new();
    // Maintain raster and neighbour order for deterministic component IDs.
    // An accepted cleanup only edits the dequeued component. Remaining bits
    // always point to the original colour, even after a manual correction.
    while word < pending.len() {
        if pending[word] == 0 {
            word += 1;
            continue;
        }
        let n = word * 64 + pending[word].trailing_zeros() as usize;
        pending[word] &= pending[word] - 1;
        let seed = ((n % width) as u32, (n / width) as u32);
        let class = color(image.get_pixel(seed.0, seed.1).0).expect("eligible colour");
        component.clear();
        queue.clear();
        queue.push_back(seed);
        let (mut a, mut b, mut c, mut d) = (seed.0, seed.1, seed.0, seed.1);
        let mut discovered = 1usize;
        let mut broad = false;
        let mut hash = identity.clone();
        while let Some((x, y)) = queue.pop_front() {
            a = a.min(x);
            b = b.min(y);
            c = c.max(x);
            d = d.max(y);
            if class >= 4
                && ((c + 1 - a) as usize > max_compact || (d + 1 - b) as usize > max_compact)
            {
                // Large process surfaces are not new G/B findings. Consume
                // their eligibility bits without storing their whole area or
                // mistaking a sampled edge for a compact indicator.
                broad = true;
                component.clear();
            }
            if !broad {
                component.push((x, y));
                hash.update(x.to_le_bytes());
                hash.update(y.to_le_bytes());
                hash.update(image.get_pixel(x, y).0);
            }
            for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let n = yy as usize * width + xx as usize;
                    let bit = 1 << (n % 64);
                    if pending[n / 64] & bit != 0 && color(image.get_pixel(xx, yy).0) == Some(class)
                    {
                        if (!broad && discovered == limits.component)
                            || queue.len() == limits.component
                        {
                            result.limited = true;
                            return result;
                        }
                        pending[n / 64] &= !bit;
                        discovered += 1;
                        queue.push_back((xx, yy));
                    }
                }
            }
        }
        if broad || component.len() < 3 {
            continue;
        }
        if class >= 4 {
            let (width, height) = ((c + 1 - a) as usize, (d + 1 - b) as usize);
            if width.min(height) < min_compact
                || width.max(height) > width.min(height) * 8
                || component.len() * 8 < width * height
                || component.iter().any(|&(x, y)| {
                    explicit
                        .iter()
                        .any(|&(l, t, r, b)| x >= l && y >= t && x < r && y < b)
                })
            {
                continue;
            }
        }
        let rect = BoxN {
            x: a as f32 / w as f32,
            y: b as f32 / h as f32,
            w: (c + 1 - a) as f32 / w as f32,
            h: (d + 1 - b) as f32 / h as f32,
        }
        .global(page.crop);
        let key = Some(hash.finalize().into());
        let request = requests
            .iter()
            // Older sessions could append opposite decisions for one finding.
            .rfind(|r| r.component == key && r.reason == NAMES[class] && r.rect == rect);
        if request.is_some_and(|r| r.keep) {
            continue;
        }
        if request.is_some() {
            let mut ring = Vec::new();
            for y in b.saturating_sub(1)..=(d + 1).min(h - 1) {
                for x in a.saturating_sub(1)..=(c + 1).min(w - 1) {
                    if x < a || x > c || y < b || y > d {
                        let p = image.get_pixel(x, y).0;
                        if px_sat(p) <= 18 {
                            ring.push(p);
                        }
                    }
                }
            }
            let surface = median_rgb_of(&ring, background);
            // A channel maximum is not alpha. Only replace the confirmed
            // connected pixels, using the locally observed neutral surface.
            let mut pixels = Vec::new();
            component.retain(|&(x, y)| {
                if protected
                    .iter()
                    .any(|&(l, t, r, b)| x >= l && y >= t && x < r && y < b)
                {
                    return true;
                }
                pixels.push((x, y));
                false
            });
            if pixels.len() > limits.plan_pixels.saturating_sub(planned_pixels) {
                result.limited = true;
                return result;
            }
            planned_pixels += pixels.len();
            edits.push(Edit { pixels, surface });
        }
        if !component.is_empty() {
            result.counts[class] += component.len();
            if result.findings.len() >= limits.findings {
                result.limited = true;
                return result;
            }
            result.findings.push(PixelFinding {
                component: key,
                reason: NAMES[class].into(),
                rect,
                pixels: component.len(),
            });
        }
    }
    // The image has remained immutable throughout discovery, so component
    // hashes and local surfaces refer to the same source for the whole batch.
    for edit in edits {
        for (x, y) in edit.pixels {
            image.put_pixel(x, y, Rgb(edit.surface));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Region;
    #[test]
    fn magenta_component_count_survives_grayscale_without_duplicate_evidence() {
        let (w, h) = (80, 60);
        let mut image = RgbImage::from_pixel(w, h, Rgb([192; 3]));
        let page = Page::new(0, "QA".into(), crate::model::Source::Image("sample".into()));
        let mask = image::GrayImage::new(w, h);
        let geometry = ImageGeometry::new((w, h), (0, 0, w, h), 0., (w, h));
        let mut qa = crate::experion_theme::run_qa_gate(&image, (w, h), 0);
        assert!(qa.passed);
        for x in 18..23 {
            image.put_pixel(x, 30, Rgb([230, 10, 215]));
        }
        let cleanup = validation::Report {
            colors: audit(&mut image, &page, &[], &mask, &geometry),
            ..Default::default()
        };
        validation::apply(&mut qa, &cleanup);
        assert!(!qa.passed);
        assert_eq!(qa.magenta_pixels, 5);
        assert_eq!(qa.pixel_findings.len(), 1);
        assert_eq!(qa.pixel_findings[0].pixels, 5);
        assert_eq!(qa.reasons, ["pixels magenta residuais: 5"]);
        assert_eq!(serde_json::to_value(&qa).unwrap()["magenta_pixels"], 5);
        let mut raw = crate::experion_theme::run_qa_gate(&image, (w, h), 0);
        assert_eq!(raw.magenta_pixels, 5);
        validation::apply(&mut raw, &cleanup);
        assert_eq!(raw.magenta_pixels, 5);
        assert_eq!(raw.reasons, qa.reasons);
    }

    #[test]
    fn dense_components_reach_the_last_pixel_without_joining_adjacent_colours() {
        let (w, h) = (960, 480);
        let mut image = RgbImage::from_fn(w, h, |x, y| {
            Rgb(if y < 100 && x < 850 {
                [255, 0, 0]
            } else if x >= 850 && y >= 99 {
                [0, 255, 255]
            } else {
                [192; 3]
            })
        });
        let page = Page::new(
            0,
            "dense".into(),
            crate::model::Source::Image("unused".into()),
        );
        let mut mask = image::GrayImage::new(w, h);
        mask.put_pixel(70, 75, image::Luma([255]));
        let g = ImageGeometry::new((w, h), (0, 0, w, h), 0., (w, h));
        let original = image.clone();
        let report = audit(&mut image, &page, &[], &mask, &g);
        assert!(!report.limited);
        assert_eq!(report.counts, [84_999, 0, 41_910, 0, 0, 0]);
        assert_eq!(report.findings.len(), 2);
        assert_eq!(image, original);
    }

    #[test]
    fn an_oversized_component_keeps_the_incomplete_audit_warning() {
        let (w, h) = (2048, 1536);
        let mut image = RgbImage::from_fn(w, h, |_, y| {
            Rgb(if y < 520 { [255, 0, 0] } else { [192; 3] })
        });
        let page = Page::new(
            0,
            "dense".into(),
            crate::model::Source::Image("unused".into()),
        );
        let mask = image::GrayImage::new(w, h);
        let g = ImageGeometry::new((w, h), (0, 0, w, h), 0., (w, h));
        assert!(audit(&mut image, &page, &[], &mask, &g).limited);
    }

    #[test]
    fn a_located_cleanup_changes_pixels_but_never_black_contours_or_units() {
        let mut image = RgbImage::from_pixel(80, 60, Rgb([192; 3]));
        for y in 20..35 {
            for x in 15..30 {
                image.put_pixel(x, y, Rgb([255, 0, 0]));
            }
        }
        image.put_pixel(20, 25, Rgb([0; 3]));
        let mut page = Page::new(
            0,
            "QA".into(),
            crate::model::Source::Image("qa-fixture".into()),
        );
        page.regions.push(Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Unit,
            text: "bar".into(),
            rect: BoxN {
                x: 0.3,
                y: 0.3,
                w: 0.15,
                h: 0.3,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        });
        // Source proof is checked by the caller; use a real temporary file to
        // construct this fixture's version without inventing metadata.
        let file =
            std::env::temp_dir().join(format!("qa-cleanup-{}.png", crate::model::new_region_id()));
        image.save(&file).unwrap();
        let source = crate::model::Source::Image(file.clone());
        let mask = image::GrayImage::new(80, 60);
        let geometry = ImageGeometry::new((80, 60), (0, 0, 80, 60), 0., (80, 60));
        for y in 21..30 {
            for x in 17..23 {
                image.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        image.put_pixel(18, 24, Rgb([160, 0, 0]));
        image.put_pixel(19, 24, Rgb([160, 0, 0]));
        image.put_pixel(20, 24, Rgb([160, 0, 0]));
        image.put_pixel(20, 25, Rgb([0; 3]));
        let findings = audit(&mut image, &page, &[], &mask, &geometry).findings;
        assert_eq!(findings.len(), 2);
        let mut request = crate::model::PixelCleanup {
            component: findings[0].component,
            keep: true,
            rect: findings[0].rect,
            reason: "pixels vermelhos residuais".into(),
            version: source.version().unwrap(),
            source,
            crop: BoxN::default(),
        };
        let kept = audit(
            &mut image,
            &page,
            std::slice::from_ref(&request),
            &mask,
            &geometry,
        );
        assert_eq!(kept.findings.len(), 1);
        assert_eq!(kept.findings[0].pixels, 3);
        let mut old = request.clone();
        old.keep = false;
        let mut legacy = image.clone();
        let latest = audit(
            &mut legacy,
            &page,
            &[old, request.clone()],
            &mask,
            &geometry,
        );
        assert_eq!(legacy, image);
        assert_eq!(latest.findings.len(), kept.findings.len());
        let mut moved = geometry;
        moved.rotation = 1.;
        assert_eq!(
            audit(
                &mut image,
                &page,
                std::slice::from_ref(&request),
                &mask,
                &moved
            )
            .findings
            .len(),
            2
        );
        request.keep = false;
        audit(&mut image, &page, &[request], &mask, &geometry);
        assert_eq!(image.get_pixel(16, 24).0, [192; 3]);
        assert_eq!(image.get_pixel(18, 24).0, [160, 0, 0]);
        let request = crate::model::PixelCleanup {
            component: findings[1].component,
            keep: false,
            rect: findings[1].rect,
            reason: findings[1].reason.clone(),
            version: crate::model::Source::Image(file.clone()).version().unwrap(),
            source: crate::model::Source::Image(file.clone()),
            crop: BoxN::default(),
        };
        audit(&mut image, &page, &[request], &mask, &geometry);
        assert_eq!(image.get_pixel(18, 24).0, [192; 3]);
        assert_eq!(image.get_pixel(20, 25).0, [0; 3]);
        assert_eq!(image.get_pixel(26, 24).0, [255, 0, 0]);
        std::fs::remove_file(file).unwrap();
    }
    fn reviewed_requests(
        image: &RgbImage,
        page: &Page,
        mask: &image::GrayImage,
        geometry: &ImageGeometry,
    ) -> (Vec<crate::model::PixelCleanup>, std::path::PathBuf) {
        let path = std::env::temp_dir().join(format!(
            "component-plan-{}.png",
            crate::model::new_region_id()
        ));
        image.save(&path).unwrap();
        let source = crate::model::Source::Image(path.clone());
        let findings = audit(&mut image.clone(), page, &[], mask, geometry).findings;
        let requests = findings
            .into_iter()
            .map(|finding| crate::model::PixelCleanup {
                component: finding.component,
                keep: false,
                rect: finding.rect,
                reason: finding.reason,
                version: source.version().unwrap(),
                source: source.clone(),
                crop: page.crop,
            })
            .collect();
        (requests, path)
    }

    #[test]
    fn late_component_finding_and_plan_limits_never_commit_an_earlier_cleanup() {
        let (w, h) = (80, 60);
        let mut source = RgbImage::from_pixel(w, h, Rgb([192; 3]));
        for (left, width, rgb) in [
            (5, 3, [240, 30, 30]),
            (20, 10, [0, 255, 255]),
            (45, 3, [255, 0, 0]),
        ] {
            for y in 10..10 + width {
                for x in left..left + width {
                    source.put_pixel(x, y, Rgb(rgb));
                }
            }
        }
        let page = Page::new(
            0,
            "transaction".into(),
            crate::model::Source::Image("unused".into()),
        );
        let mask = image::GrayImage::new(w, h);
        let geometry = ImageGeometry::new((w, h), (0, 0, w, h), 0., (w, h));
        let (requests, path) = reviewed_requests(&source, &page, &mask, &geometry);
        assert_eq!(requests.len(), 3);
        let first = std::slice::from_ref(&requests[0]);
        for (limits, requests) in [
            (
                Limits {
                    component: 20,
                    ..LIMITS
                },
                first,
            ),
            (
                Limits {
                    findings: 1,
                    ..LIMITS
                },
                first,
            ),
            (
                Limits {
                    plan_pixels: 9,
                    ..LIMITS
                },
                requests.as_slice(),
            ),
        ] {
            let mut image = source.clone();
            let report = audit_with_limits(&mut image, &page, requests, &mask, &geometry, limits);
            assert!(report.limited);
            assert_eq!(
                image, source,
                "A failed batch must leave every source pixel intact"
            );
        }
        let mut image = source.clone();
        let report = audit(&mut image, &page, &requests, &mask, &geometry);
        assert!(!report.limited);
        assert!(report.findings.is_empty());
        assert!(image.pixels().all(|p| p.0 == [192; 3]));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_reviewed_ring_preserves_its_disconnected_island_and_rejects_changed_ink() {
        let (w, h) = (80, 60);
        let mut source = RgbImage::from_pixel(w, h, Rgb([192; 3]));
        for y in 10..35 {
            for x in 10..35 {
                if x == 10
                    || x == 34
                    || y == 10
                    || y == 34
                    || (20..23).contains(&x) && (20..23).contains(&y)
                {
                    source.put_pixel(x, y, Rgb([240, 30, 30]));
                }
            }
        }
        source.put_pixel(45, 20, Rgb([0; 3]));
        let page = Page::new(
            0,
            "ring".into(),
            crate::model::Source::Image("unused".into()),
        );
        let mask = image::GrayImage::new(w, h);
        let geometry = ImageGeometry::new((w, h), (0, 0, w, h), 0., (w, h));
        let (requests, path) = reviewed_requests(&source, &page, &mask, &geometry);
        assert_eq!(requests.len(), 2);
        let mut changed = source.clone();
        changed.put_pixel(10, 20, Rgb([230, 30, 30]));
        let unchanged = changed.clone();
        let stale = audit(&mut changed, &page, &requests[..1], &mask, &geometry);
        assert!(!stale.limited);
        assert_eq!(
            changed, unchanged,
            "Same bounds are not the same source component"
        );
        let mut image = source.clone();
        let report = audit(&mut image, &page, &requests[..1], &mask, &geometry);
        assert!(!report.limited);
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].pixels, 9);
        for (x, y, pixel) in source.enumerate_pixels() {
            let ring = (10..35).contains(&x)
                && (10..35).contains(&y)
                && (x == 10 || x == 34 || y == 10 || y == 34);
            assert_eq!(
                image.get_pixel(x, y).0,
                if ring { [192; 3] } else { pixel.0 }
            );
        }
        std::fs::remove_file(path).unwrap();
    }
    fn compact_unknown_colors() -> (RgbImage, Page, image::GrayImage, ImageGeometry) {
        let (w, h) = (100, 70);
        let mut source = RgbImage::from_pixel(w, h, Rgb([192; 3]));
        for (left, rgb) in [(10, [0, 210, 40]), (60, [20, 40, 230])] {
            for y in 10..30 {
                for x in left..left + 24 {
                    source.put_pixel(x, y, Rgb(rgb));
                }
            }
        }
        let page = Page::new(
            0,
            "unknown".into(),
            crate::model::Source::Image("unused".into()),
        );
        (
            source,
            page,
            image::GrayImage::new(w, h),
            ImageGeometry::new((w, h), (0, 0, w, h), 0., (w, h)),
        )
    }

    #[test]
    fn unknown_compact_green_and_blue_cannot_pass_only_by_losing_color() {
        let (source, page, mask, geometry) = compact_unknown_colors();
        let mut image = source.clone();
        let evidence = audit(&mut image, &page, &[], &mask, &geometry);
        assert_eq!(
            image, source,
            "Uncertain color is never permission to erase"
        );
        assert_eq!(evidence.findings.len(), 2);
        assert_eq!(evidence.counts, [0, 0, 0, 0, 480, 480]);
        for pixel in image.pixels_mut() {
            *pixel = Rgb([luma(pixel.0); 3]);
        }
        let mut qa = crate::experion_theme::run_qa_gate(&image, image.dimensions(), 0);
        assert!(
            qa.passed,
            "The former final-only gate loses both color witnesses"
        );
        validation::apply(
            &mut qa,
            &validation::Report {
                colors: evidence,
                ..Default::default()
            },
        );
        assert!(!qa.passed);
        assert_eq!(qa.pixel_findings.len(), 2);
        assert_eq!(
            qa.reasons,
            [
                "pixels verdes residuais: 480",
                "pixels azuis residuais: 480"
            ]
        );
    }

    #[test]
    fn explicit_keep_protect_and_proved_legend_ink_stay_out_of_the_new_color_gate() {
        let (source, page, mask, geometry) = compact_unknown_colors();
        for kind in [Kind::Value, Kind::Protect] {
            let mut protected = page.clone();
            let mut r: Region = serde_json::from_value(serde_json::json!({
                "kind": "Label", "text": "STATIC KEY", "rect": {"x":0.1,"y":10./70.,"w":0.24,"h":20./70.}
            })).unwrap();
            r.kind = kind;
            r.manual = kind != Kind::Protect;
            r.remove = false;
            r.review_choice = Some(crate::model::ReviewChoice::Keep);
            protected.regions.push(r);
            let mut image = source.clone();
            let report = audit(&mut image, &protected, &[], &mask, &geometry);
            assert_eq!(image, source);
            assert_eq!(report.findings.len(), 1);
            assert_eq!(report.findings[0].reason, "pixels azuis residuais");
        }
        // The semantic mask is source proof from existing legend/static plans,
        // not a blanket exemption for unknown text or a region's bounding box.
        let mut legend = mask.clone();
        for y in 10..30 {
            for x in 10..34 {
                legend.put_pixel(x, y, image::Luma([255]));
            }
        }
        let report = audit(&mut source.clone(), &page, &[], &legend, &geometry);
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].reason, "pixels azuis residuais");
    }

    #[test]
    fn compact_color_receipts_keep_one_source_component_and_remove_only_the_other() {
        let (source, page, mask, geometry) = compact_unknown_colors();
        let (mut requests, path) = reviewed_requests(&source, &page, &mask, &geometry);
        assert_eq!(requests.len(), 2);
        requests[0].keep = true;
        let mut image = source.clone();
        let report = audit(&mut image, &page, &requests, &mask, &geometry);
        assert!(!report.limited);
        assert!(report.findings.is_empty());
        for (x, y, pixel) in source.enumerate_pixels() {
            let removed = (60..84).contains(&x) && (10..30).contains(&y);
            assert_eq!(
                image.get_pixel(x, y).0,
                if removed { [192; 3] } else { pixel.0 }
            );
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn broad_green_surface_and_blue_tube_do_not_trigger_a_compact_gate_or_sampling_limit() {
        let (w, h) = (2048, 1536);
        let source = RgbImage::from_fn(w, h, |x, y| {
            Rgb(if y < 520 {
                [0, 210, 40]
            } else if (700..703).contains(&y) && (10..2000).contains(&x) {
                [20, 40, 230]
            } else {
                [192; 3]
            })
        });
        let page = Page::new(
            0,
            "surface".into(),
            crate::model::Source::Image("unused".into()),
        );
        let geometry = ImageGeometry::new((w, h), (0, 0, w, h), 0., (w, h));
        let mask = image::GrayImage::new(w, h);
        let mut image = source.clone();
        let report = audit(&mut image, &page, &[], &mask, &geometry);
        assert!(
            !report.limited,
            "A broad non-candidate must not exhaust a compact-candidate budget"
        );
        assert!(report.findings.is_empty());
        assert_eq!(image, source);
    }
}

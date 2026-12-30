//! Source-only proof of a framed engineering illustration, never a fill model.
use super::*;
use crate::model::{Kind, Page};
use crate::pixel_ops::{luma, px_sat};

#[derive(Clone, Debug, Serialize)]
pub(crate) struct FrameProof {
    pub frame: [u32; 4],
    pub bounds: [u32; 4],
    pub detailed_rows: usize,
    pub detailed_columns: usize,
}

#[derive(Default)]
pub(crate) struct StaticPlans {
    pub proofs: Vec<FrameProof>,
}

fn white(source: &RgbImage, x: u32, y: u32) -> bool {
    let p = source.get_pixel(x, y).0;
    p.iter().all(|&c| c >= 248) && px_sat(p) <= 4
}

fn texture(source: &RgbImage, [x, y, w, h]: [u32; 4]) -> Option<(usize, usize)> {
    let (x, y, w, h) = (x + 8, y + 8, w - 16, h - 17);
    let mut band = 0usize;
    let mut rows = 0usize;
    for j in y..y + h {
        let mut transitions = 0;
        let mut last = false;
        for i in x..x + w {
            let p = source.get_pixel(i, j).0;
            // A light readout, white lettering, chromatic state or a dark
            // equipment face is not part of this low-contrast raster proof.
            if px_sat(p) > 4 || p.iter().any(|&v| v > 194) {
                return None;
            }
            band += usize::from(p.iter().all(|&v| v >= 128));
            let dark = luma(p) < 180;
            transitions += usize::from(i != x && last != dark);
            last = dark;
        }
        rows += usize::from(transitions >= 6);
    }
    if band * 100 < w as usize * h as usize * 97 || rows * 10 < h as usize * 7 {
        return None;
    }
    let mut columns = 0usize;
    for i in x..x + w {
        let mut transitions = 0;
        let mut last = false;
        for j in y..y + h {
            let dark = luma(source.get_pixel(i, j).0) < 180;
            transitions += usize::from(j != y && last != dark);
            last = dark;
        }
        columns += usize::from(transitions >= 6);
    }
    (columns * 4 >= w as usize * 3).then_some((rows, columns))
}

impl StaticPlans {
    pub fn capture(source: &RgbImage, page: &Page) -> Self {
        let (w, h) = source.dimensions();
        if w < 96 || h < 80 {
            return Self::default();
        }
        let mut proofs: Vec<FrameProof> = Vec::new();
        let mut row = vec![false; w as usize];
        for y in 1..h.saturating_sub(80) {
            for x in 0..w {
                row[x as usize] = white(source, x, y);
            }
            // Signal dashes may cross a frame. Bridge at most four source
            // pixels when both ends are white; never invent a missing side.
            let mut x = 0usize;
            while x < row.len() {
                if row[x] {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < row.len() && !row[x] {
                    x += 1;
                }
                if start > 0 && x < row.len() && x - start <= 4 {
                    row[start..x].fill(true);
                }
            }
            let mut x = 0usize;
            while x < row.len() {
                if !row[x] {
                    x += 1;
                    continue;
                }
                let left = x as u32;
                while x < row.len() && row[x] {
                    x += 1;
                }
                let right = x as u32;
                let width = right - left;
                if !(96..=640).contains(&width)
                    || (left..right).filter(|&i| white(source, i, y - 1)).count() * 100
                        >= width as usize * 95
                    || proofs.iter().any(|p| {
                        y >= p.frame[1]
                            && y < p.frame[1] + p.frame[3]
                            && left.abs_diff(p.frame[0]) <= 8
                            && width.abs_diff(p.frame[2]) <= 8
                    })
                {
                    continue;
                }
                for bottom in y + 80..h.min(y + 320) {
                    let height = bottom - y + 1;
                    if (left..right).filter(|&i| white(source, i, bottom)).count() * 100
                        < width as usize * 85
                        || [left, right - 1].iter().any(|&i| {
                            (y..=bottom).filter(|&j| white(source, i, j)).count() * 100
                                < height as usize * 85
                        })
                    {
                        continue;
                    }
                    let frame = [left, y, width, height];
                    let Some((rows, columns)) = texture(source, frame) else {
                        continue;
                    };
                    // Include the short continuation of raster strokes beyond
                    // the annotation frame. A semantic region anywhere in this
                    // guard rejects the complete proof, including explicit Keep.
                    let pad = width / 8;
                    let (a, b, c, d) = (
                        left.saturating_sub(pad),
                        y.saturating_sub(pad),
                        (right + pad).min(w),
                        (bottom + 1 + pad).min(h),
                    );
                    let overlaps = page.regions.iter().any(|r| {
                        if !(r.manual
                            || r.independently_confirmed
                            || matches!(
                                r.kind,
                                Kind::Tag
                                    | Kind::Unit
                                    | Kind::Value
                                    | Kind::Status
                                    | Kind::Alarm
                                    | Kind::ActiveAlarm
                                    | Kind::Interlock
                                    | Kind::Protect
                            ))
                        {
                            return false;
                        }
                        let Some(local) = r.rect.clipped_local(page.crop) else {
                            return false;
                        };
                        let (rx, ry, rr, rb) = local.to_pixel_rect(w, h);
                        rx < c && rr > a && ry < d && rb > b
                    });
                    if overlaps
                        || (b..d).any(|j| (a..c).any(|i| px_sat(source.get_pixel(i, j).0) > 4))
                    {
                        continue;
                    }
                    if proofs.len() == 32 {
                        // No partial acceptance when the bounded proof budget
                        // is exceeded; the normal fill checks still apply.
                        return Self::default();
                    }
                    proofs.push(FrameProof {
                        frame,
                        bounds: [a, b, c - a, d - b],
                        detailed_rows: rows,
                        detailed_columns: columns,
                    });
                    break;
                }
            }
        }
        Self { proofs }
    }

    pub fn preserve(&self, source: &RgbImage, current: &mut RgbImage, mask: &mut GrayImage) {
        for proof in &self.proofs {
            let [x, y, w, h] = proof.bounds;
            for j in y..y + h {
                for i in x..x + w {
                    current.put_pixel(i, j, *source.get_pixel(i, j));
                    mask.put_pixel(i, j, image::Luma([255]));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BoxN, Region, ReviewChoice, Source};
    use image::Rgb;

    fn fixture() -> (RgbImage, Page) {
        let mut src = RgbImage::from_pixel(440, 260, Rgb([192; 3]));
        for y in 40..190 {
            for x in 70..370 {
                src.put_pixel(
                    x,
                    y,
                    Rgb([if !(74..366).contains(&x) || !(44..186).contains(&y) {
                        255
                    } else if (x / 8 + y / 8) % 2 == 0 {
                        146
                    } else {
                        192
                    }; 3]),
                );
            }
        }
        let page = Page::new(
            0,
            "unrelated name".into(),
            Source::Image("arbitrary.png".into()),
        );
        (src, page)
    }

    #[test]
    fn framed_raster_preserves_all_pixels_and_records_source_proof() {
        let (src, page) = fixture();
        let plan = StaticPlans::capture(&src, &page);
        assert_eq!(plan.proofs.len(), 1);
        let mut current = src.clone();
        for x in 180..220 {
            current.put_pixel(x, 100, Rgb([192; 3]));
        }
        let mut mask = GrayImage::new(src.width(), src.height());
        plan.preserve(&src, &mut current, &mut mask);
        assert_eq!(src, current);
        assert_eq!(mask.get_pixel(190, 100)[0], 255);
        assert!(controller::visit_page(&src, &current, &mask, false, |_| panic!()).is_ok());
    }

    #[test]
    fn flat_fills_tanks_tables_bright_readouts_and_chromatic_states_are_not_plans() {
        let (src, page) = fixture();
        for variant in 0..5 {
            let mut p = src.clone();
            for y in 48..182 {
                for x in 78..362 {
                    let tone = match variant {
                        0 => [128; 3],
                        1 => [if (x / 8) % 2 == 0 { 146 } else { 192 }; 3],
                        2 => [if (y / 8) % 2 == 0 { 146 } else { 192 }; 3],
                        3 if (100..120).contains(&y) && (150..210).contains(&x) => [221; 3],
                        4 if (100..120).contains(&y) && (150..210).contains(&x) => [220, 80, 80],
                        _ => src.get_pixel(x, y).0,
                    };
                    p.put_pixel(x, y, Rgb(tone));
                }
            }
            assert!(
                StaticPlans::capture(&p, &page).proofs.is_empty(),
                "variant {variant}"
            );
        }
    }

    #[test]
    fn any_semantic_data_or_explicit_decision_vetoes_the_full_guard() {
        let (src, mut page) = fixture();
        for kind in [
            Kind::Tag,
            Kind::Unit,
            Kind::Value,
            Kind::Status,
            Kind::ActiveAlarm,
            Kind::Protect,
            Kind::Label,
        ] {
            page.regions = vec![Region {
                uid: crate::model::new_region_id(),
                text: "evidence".into(),
                kind,
                rect: BoxN {
                    x: 0.4,
                    y: 0.35,
                    w: 0.08,
                    h: 0.05,
                },
                manual: true,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: false,
                removal_requested: false,
                review_choice: Some(ReviewChoice::Keep),
            }];
            assert!(
                StaticPlans::capture(&src, &page).proofs.is_empty(),
                "{kind:?}"
            );
        }
    }

    #[test]
    #[ignore = "requires an explicitly supplied private inspection; no customer data in Git"]
    fn native_static_plan_source_proof() -> anyhow::Result<()> {
        let input =
            std::path::PathBuf::from(std::env::var_os("HMI_TEST_STATIC_PLAN_INSPECTION").unwrap());
        let output =
            std::path::PathBuf::from(std::env::var_os("HMI_TEST_STATIC_PLAN_OUTPUT").unwrap());
        std::fs::create_dir(&output)?;
        let q: serde_json::Value =
            serde_json::from_slice(&std::fs::read(input.join("quality.json"))?)?;
        let s: serde_json::Value =
            serde_json::from_slice(&std::fs::read(input.join("review-session.pivision"))?)?;
        let mut page: Page = serde_json::from_value(s["pages"][0].clone())?;
        let sw = q["geometry"]["source_size"][0].as_u64().unwrap() as u32;
        let sh = q["geometry"]["source_size"][1].as_u64().unwrap() as u32;
        let c = &q["geometry"]["crop"];
        let (cx, cy, w, h) = (
            c[0].as_u64().unwrap() as u32,
            c[1].as_u64().unwrap() as u32,
            c[2].as_u64().unwrap() as u32,
            c[3].as_u64().unwrap() as u32,
        );
        let ox = (q["source_crop"]["x"].as_f64().unwrap() * f64::from(sw)).round() as u32;
        let oy = (q["source_crop"]["y"].as_f64().unwrap() * f64::from(sh)).round() as u32;
        let source = image::open(input.join("original-crop.png"))?.to_rgb8();
        let source = image::imageops::crop_imm(&source, cx - ox, cy - oy, w, h).to_image();
        let geometry =
            crate::image_geometry::ImageGeometry::new((sw, sh), (cx, cy, w, h), 0., (3072, 1806));
        page.crop = geometry.source_crop();
        let plans = StaticPlans::capture(&source, &page);
        let expected: usize = std::env::var("HMI_TEST_STATIC_PLAN_COUNT")
            .unwrap()
            .parse()?;
        anyhow::ensure!(
            plans.proofs.len() == expected,
            "Unexpected source proof count: {:?}",
            plans.proofs
        );
        let mut current = image::open(input.join("stage-before-annunciators.png"))?.to_rgb8();
        anyhow::ensure!(
            current.dimensions() == source.dimensions(),
            "Inspection geometry differs"
        );
        let differences = |img: &RgbImage| -> usize {
            plans
                .proofs
                .iter()
                .map(|p| {
                    let [x, y, w, h] = p.bounds;
                    (y..y + h)
                        .map(|j| {
                            (x..x + w)
                                .filter(|&i| img.get_pixel(i, j) != source.get_pixel(i, j))
                                .count()
                        })
                        .sum::<usize>()
                })
                .sum()
        };
        let changed_before = differences(&current);
        let mut mask = GrayImage::new(w, h);
        controller::protect_text(&mut mask, &page, &geometry)?;
        plans.preserve(&source, &mut current, &mut mask);
        anyhow::ensure!(
            differences(&current) == 0,
            "Illustration pixels were not preserved"
        );
        let mut eligible = 0;
        let report = controller::visit_page(&source, &current, &mask, false, |_| {
            eligible += 1;
            Ok(())
        })?;
        current.save(output.join("preserved.png"))?;
        std::fs::write(
            output.join("proof.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "proofs":plans.proofs,"repaired_illustration_pixels":changed_before,
                "remaining_illustration_differences":0,"oversized":report,"other_candidates":eligible
            }))?,
        )?;
        Ok(())
    }
}

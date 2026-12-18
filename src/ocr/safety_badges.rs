//! Recover missed, compact active seals without inferring their identifier from color.
use super::*;

fn candidates(rgb: &RgbImage, detections: &[Detection]) -> Vec<BoxN> {
    let (w, h) = rgb.dimensions();
    let red = |x, y| {
        let p = rgb.get_pixel(x, y).0;
        p[0] >= 160 && p[0].saturating_sub(p[1]) >= 50 && p[0].saturating_sub(p[2]) >= 50
    };
    let mut boxes: Vec<BoxN> = Vec::new();
    for tag in detections.iter().filter(|d| d.confidence >= 0.9) {
        let Some(name) = normalize_tag(&tag.text) else {
            continue;
        };
        if !["SDV-", "BDV-", "XV-"].iter().any(|p| name.starts_with(p)) {
            continue;
        }
        let font = (tag.rect.h * h as f32).round().max(4.) as u32;
        let (a, b, c, d) = tag.rect.to_pixel_rect(w, h);
        let x0 = a.saturating_sub(font * 3);
        let x1 = (c + font * 3).min(w);
        let y0 = b.saturating_sub(font);
        let y1 = (d + font * 7).min(h);
        let (sw, sh) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let mut seen = vec![false; sw * sh];
        let mut fill = crate::cv::components::FloodFill::default();
        for y in 0..sh {
            for x in 0..sw {
                if seen[y * sw + x] || !red(x0 + x as u32, y0 + y as u32) {
                    continue;
                }
                let component = fill.take((sw, sh), (x, y), &mut seen, 1, |xx, yy, _, _| {
                    red(x0 + xx as u32, y0 + yy as u32)
                });
                let (a, b, c, d) = component.bounds;
                let (bw, bh) = ((c - a + 1) as u32, (d - b + 1) as u32);
                if bw < font / 3
                    || bh < font / 3
                    || bw > font * 5
                    || bh > font * 5
                    || component.points.len() * 100 < (bw * bh) as usize * 40
                {
                    continue;
                }
                let left = (x0 + a as u32).saturating_sub(2);
                let top = (y0 + b as u32).saturating_sub(2);
                let right = (x0 + c as u32 + 3).min(w);
                let bottom = (y0 + d as u32 + 3).min(h);
                let rect = BoxN {
                    x: left as f32 / w as f32,
                    y: top as f32 / h as f32,
                    w: (right - left) as f32 / w as f32,
                    h: (bottom - top) as f32 / h as f32,
                };
                if detections.iter().any(|d| {
                    d.confidence >= 0.85
                        && crate::safety::semantic_kind(&d.text) == Some(Kind::Interlock)
                        && overlaps(d.rect, rect)
                }) || boxes.iter().any(|b| b.iou(rect) > 0.5)
                {
                    continue;
                }
                boxes.push(rect);
                if boxes.len() >= 32 {
                    return boxes;
                }
            }
        }
    }
    boxes
}

pub(super) fn recover(
    models: &Path,
    rgb: &RgbImage,
    detections: &[Detection],
    cancel: &AtomicBool,
) -> Result<Vec<Detection>> {
    let mut recovered = Vec::new();
    for rect in candidates(rgb, detections) {
        check_cancel(cancel)?;
        let (x0, y0, x1, y1) = rect.to_pixel_rect(rgb.width(), rgb.height());
        let patch = image::imageops::crop_imm(rgb, x0, y0, x1 - x0, y1 - y0).to_image();
        for turn in [0, 90, 270] {
            let oriented = match turn {
                90 => image::imageops::rotate90(&patch),
                270 => image::imageops::rotate270(&patch),
                _ => patch.clone(),
            };
            let full = BoxN {
                x: 0.,
                y: 0.,
                w: 1.,
                h: 1.,
            };
            let lines = paddle::lines_cancellable(models, &oriented, &[full], cancel)?;
            if let Some(d) = lines.into_iter().find(|d| {
                d.confidence >= 0.9
                    && crate::safety::semantic_kind(&d.text) == Some(Kind::Interlock)
            }) {
                recovered.push(Detection {
                    text: d.text,
                    confidence: d.confidence,
                    rect,
                    char_boxes: vec![],
                    engine: Engine::LineRecognition,
                });
                break;
            }
        }
    }
    Ok(recovered)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missed_seal_candidates_require_dense_compact_red_and_shutdown_context() {
        let mut rgb = RgbImage::from_pixel(600, 400, image::Rgb([192; 3]));
        for y in 140..170 {
            for x in 265..280 {
                rgb.put_pixel(x, y, image::Rgb([255, 0, 0]));
            }
        }
        for x in 230..330 {
            rgb.put_pixel(x, 180, image::Rgb([255, 0, 0]));
        }
        let tag = Detection {
            text: "SDV-1001".into(),
            rect: BoxN {
                x: 0.4,
                y: 0.3,
                w: 0.1,
                h: 0.025,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        let boxes = candidates(&rgb, std::slice::from_ref(&tag));
        assert_eq!(boxes.len(), 1);
        let known = Detection {
            text: "PSD".into(),
            rect: boxes[0],
            ..tag.clone()
        };
        assert!(candidates(&rgb, &[tag.clone(), known]).is_empty());
        assert!(candidates(
            &rgb,
            &[Detection {
                text: "LABEL".into(),
                ..tag
            }]
        )
        .is_empty());
    }
}

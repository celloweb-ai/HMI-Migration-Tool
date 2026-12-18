use super::{dominant, luma, median_rgb_of, px_sat};
use crate::{
    hmi_seg::{self, HmiSegMap, SemanticClass},
    model::{BoxN, Kind, Page, Settings},
};
use image::{Rgb, RgbImage};
use std::{collections::VecDeque, sync::Arc};

pub(super) struct Layer {
    pub map: Arc<HmiSegMap>,
    source: RgbImage,
    threshold: f32,
    confirmed_dynamic: Vec<bool>,
}

pub(super) struct CleanupSnapshot {
    x: u32,
    y: u32,
    previous: RgbImage,
}

impl Layer {
    /// Static protection restores the filtered pixels, never the pre-denoise noise.
    #[cfg(test)]
    pub fn set_cleanup_source(&mut self, image: &RgbImage) {
        debug_assert_eq!(image.dimensions(), self.source.dimensions());
        self.source.clone_from(image);
    }
    #[cfg(test)]
    pub(super) fn static_test_prediction(image: &RgbImage, rect: BoxN) -> Self {
        let (w, h) = image.dimensions();
        let n = (w * h) as usize;
        let mut map = HmiSegMap {
            width: w,
            height: h,
            class_ids: vec![0; n],
            confidences: vec![0.; n],
        };
        let (x0, y0, x1, y1) = rect.to_pixel_rect(w, h);
        for y in y0..y1 {
            for x in x0..x1 {
                let i = (y * w + x) as usize;
                map.class_ids[i] = 2;
                map.confidences[i] = 0.99;
            }
        }
        Self {
            map: Arc::new(map),
            source: image.clone(),
            threshold: 0.65,
            confirmed_dynamic: vec![false; n],
        }
    }
    pub fn prepare(image: &RgbImage, page: &Page, settings: &Settings) -> Option<Self> {
        let map = hmi_seg::segment(image, settings.onnx_seg_mode)?;
        let threshold = hmi_seg::MIN_CONFIDENCE;
        let mut layer = Self {
            map,
            source: image.clone(),
            threshold,
            confirmed_dynamic: vec![false; (image.width() * image.height()) as usize],
        };
        layer.confirm_ocr_removals(page, settings);
        Some(layer)
    }

    fn confirm_ocr_removals(&mut self, page: &Page, settings: &Settings) {
        let (w, h) = self.source.dimensions();
        for region in &page.regions {
            if !super::region_is_removable(region, page, settings)
                || (region.kind == Kind::Value
                    && !(region.independently_confirmed || region.manual))
            {
                continue;
            }
            let Some(rect) = region.effective_numeric_rect().clipped_local(page.crop) else {
                continue;
            };
            let (x0, y0, x1, y1) = rect.to_pixel_rect(w, h);
            let pad = if region.kind == Kind::Status { 8 } else { 2 };
            for y in y0.saturating_sub(pad)..(y1 + pad).min(h) {
                for x in x0.saturating_sub(pad)..(x1 + pad).min(w) {
                    self.confirmed_dynamic[(y * w + x) as usize] = true;
                }
            }
        }
    }

    /// Color alarms, level pointers and system controls have their own validated
    /// geometry. A semantic misclassification must not paint them back afterwards.
    pub fn snapshot(&self, image: &RgbImage, target: Option<BoxN>) -> CleanupSnapshot {
        debug_assert_eq!(image.dimensions(), self.source.dimensions());
        let (w, h) = image.dimensions();
        let (x, y, width, height) = if let Some(rect) = target {
            if !rect.valid() {
                (0, 0, 0, 0)
            } else {
                let (x0, y0, x1, y1) = rect.to_pixel_rect(w, h);
                // Includes the bounded left-alarm search, its outline and AA fringe.
                let x = x0.saturating_sub(256);
                let y = y0.saturating_sub(32);
                (x, y, (x1 + 32).min(w) - x, (y1 + 32).min(h) - y)
            }
        } else {
            (0, 0, w, h)
        };
        CleanupSnapshot {
            x,
            y,
            previous: image::imageops::crop_imm(image, x, y, width, height).to_image(),
        }
    }

    pub fn confirm_snapshot(&mut self, before: CleanupSnapshot, after: &RgbImage) {
        for (x, y, left) in before.previous.enumerate_pixels() {
            let x = x + before.x;
            let y = y + before.y;
            if left != after.get_pixel(x, y) {
                self.confirmed_dynamic[(y * self.map.width + x) as usize] = true;
            }
        }
    }

    pub fn protects(&self, x: usize, y: usize) -> bool {
        let i = y * self.map.width as usize + x;
        !self.confirmed_dynamic.get(i).copied().unwrap_or(false)
            && self
                .map
                .is_protected_static(x as u32, y as u32, self.threshold)
    }

    /// Restore the added static protection after all heuristic cleanup passes, before
    /// palette/background conversion. It also covers cleaners that paint whole rectangles.
    pub fn apply(&self, image: &mut RgbImage, page: &Page, settings: &Settings) {
        let (w, h) = image.dimensions();
        if image.dimensions() != self.source.dimensions() {
            return;
        }
        let n = (w * h) as usize;
        // Bit 1: OCR text/units. Bit 2: an explicit keep decision, including the
        // global value switch. A misclassified mode/alarm must not bypass it.
        let mut protection = vec![0u8; n];
        let mut badge_candidates = Vec::new();
        for region in &page.regions {
            let manual_keep = (crate::safety::is_safety(region)
                && !crate::safety::removable(region, settings))
                || region.kind == Kind::Protect
                || (region.kind == Kind::Value && !settings.remove_values)
                || (region.manual
                    && matches!(region.kind, Kind::Value | Kind::Status)
                    && !region.remove);
            let text_keep = matches!(region.kind, Kind::Tag | Kind::Label)
                || (region.kind == Kind::Unit && !super::region_is_removable(region,page,settings))
                // An unchecked OCR candidate is not permission for NN to bypass the checkbox.
                // This is soft protection: it must not restore a competing, confirmed removal.
                || (region.kind == Kind::Value && !region.remove);
            let Some(rect) = region.rect.clipped_local(page.crop) else {
                continue;
            };
            if region.kind == Kind::Status && region.remove {
                badge_candidates.push(rect);
            }
            if !manual_keep && !text_keep || !rect.valid() {
                continue;
            }
            let (x0, y0, x1, y1) = rect.to_pixel_rect(w, h);
            for y in y0..y1 {
                for x in x0..x1 {
                    protection[(y * w + x) as usize] |= if manual_keep { 3 } else { 1 };
                }
            }
        }
        let background = dominant(&self.source);
        let mut visited = vec![false; n];
        for seed in 0..n {
            let class = self.map.class_ids[seed];
            let role = SemanticClass::from_id(class);
            let enabled = match role {
                SemanticClass::DynamicValue => settings.remove_values,
                SemanticClass::DynamicMode => {
                    settings.remove_dynamic_status || settings.clean_experion_controls
                }
                SemanticClass::Alarm => settings.remove_dynamic_status,
                _ => false,
            };
            if !enabled || visited[seed] || self.map.confidences[seed] < self.threshold {
                continue;
            }
            let mut queue = VecDeque::from([seed]);
            visited[seed] = true;
            let mut pixels = Vec::new();
            let mut area = 0usize;
            let mut confidence = 0.;
            let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
            let mut manual_keep = false;
            let mut already_cleaned = false;
            let mut touches_text = false;
            let mut local_background = Vec::new();
            // A failed/unsuitable model cannot turn a whole canvas into one erase rectangle.
            let max_area = (n / 20).max(64);
            while let Some(i) = queue.pop_front() {
                let x = i as u32 % w;
                let y = i as u32 / w;
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
                area += 1;
                confidence += self.map.confidences[i];
                manual_keep |= protection[i] & 2 != 0;
                touches_text |= protection[i] & 1 != 0;
                already_cleaned |= self.confirmed_dynamic[i];
                if self.confirmed_dynamic[i] && local_background.len() < 128 {
                    let pixel = image.get_pixel(x, y).0;
                    if px_sat(pixel) <= 20 && luma(pixel) >= 140 {
                        local_background.push(pixel);
                    }
                }
                if pixels.len() < max_area {
                    pixels.push(i);
                }
                for next in [
                    x.checked_sub(1).map(|_| i - 1),
                    (x + 1 < w).then_some(i + 1),
                    y.checked_sub(1).map(|_| i - w as usize),
                    (y + 1 < h).then_some(i + w as usize),
                ]
                .into_iter()
                .flatten()
                {
                    if !visited[next]
                        && self.map.class_ids[next] == class
                        && self.map.confidences[next] >= self.threshold
                    {
                        visited[next] = true;
                        queue.push_back(next);
                    }
                }
            }
            if manual_keep || area < 4 || area > max_area {
                continue;
            }
            if role == SemanticClass::DynamicMode && touches_text {
                continue;
            }
            let bbox = BoxN {
                x: x0 as f32 / w as f32,
                y: y0 as f32 / h as f32,
                w: (x1 - x0) as f32 / w as f32,
                h: (y1 - y0) as f32 / h as f32,
            };
            // A model prediction alone never authorizes mode/alarm removal.
            if matches!(role, SemanticClass::DynamicMode | SemanticClass::Alarm)
                && !page.regions.iter().any(|r| {
                    super::region_is_removable(r, page, settings)
                        && crate::safety::confirmed(r)
                        && matches!(r.kind, Kind::Status | Kind::Alarm)
                        && r.rect
                            .clipped_local(page.crop)
                            .is_some_and(|b| b.iou(bbox) > 0.05 || b.contains_center(bbox))
                })
            {
                continue;
            }
            // OCR's numeric classification is independent evidence against a mode
            // badge, including rejected numeric candidates on valve geometry.
            if role == SemanticClass::DynamicMode
                && page.regions.iter().any(|r| {
                    r.kind == Kind::Value
                        && (r.rect.local(page.crop).iou(bbox) >= 0.15
                            || r.rect.local(page.crop).contains_center(bbox))
                })
            {
                continue;
            }
            if role == SemanticClass::DynamicValue
                && ((x1 - x0) > w / 2 || (y1 - y0) > (h / 6).max(32))
            {
                continue;
            }
            if role == SemanticClass::DynamicMode
                && self
                    .map
                    .class_coverage(bbox, SemanticClass::DynamicMode as u8, self.threshold)
                    < 0.15
            {
                continue;
            }
            if role == SemanticClass::DynamicMode
                && (confidence / (area as f32) < self.threshold.max(0.75))
                && !badge_candidates
                    .iter()
                    .any(|b| b.iou(bbox) > 0.05 || b.contains_center(bbox))
            {
                continue;
            }
            if role == SemanticClass::DynamicMode
                && ((x1 - x0) > (w / 8).max(32) || (y1 - y0) > (h / 10).max(24))
            {
                continue;
            }
            // Reuse the established local infill when supplementing another reading
            // in the same field. A canvas-colored repaint would create ghost digits.
            let fill = if already_cleaned {
                median_rgb_of(&local_background, background)
            } else if role == SemanticClass::DynamicValue {
                let step = (pixels.len() / 256).max(1);
                let mut samples: Vec<_> = pixels
                    .iter()
                    .step_by(step)
                    .filter_map(|&i| {
                        let pixel = image.get_pixel(i as u32 % w, i as u32 / w).0;
                        (px_sat(pixel) <= 20 && luma(pixel) >= 140).then_some(pixel)
                    })
                    .collect();
                if samples.len() < 8 {
                    let pad = ((y1 - y0) / 3).clamp(3, 12);
                    for y in y0.saturating_sub(pad)..(y1 + pad).min(h) {
                        for x in x0.saturating_sub(pad)..(x1 + pad).min(w) {
                            let p = image.get_pixel(x, y).0;
                            if px_sat(p) <= 20 && luma(p) >= 140 {
                                samples.push(p);
                            }
                        }
                    }
                }
                median_rgb_of(&samples, background)
            } else {
                background
            };
            if role == SemanticClass::DynamicValue {
                self.clean_dynamic_ink(image, &pixels, (x0, y0, x1, y1), fill, &protection);
                continue;
            }
            for i in pixels {
                let x = i as u32 % w;
                let y = i as u32 / w;
                if protection[i] != 0
                    || self.confirmed_dynamic[i]
                    || self.protects(x as usize, y as usize)
                {
                    continue;
                }
                // Model alarm predictions complement the color cleaners, never recoloring
                // neutral lines merely because a classifier called them an alarm.
                if role == SemanticClass::Alarm
                    && (px_sat(self.source.get_pixel(x, y).0) < 28
                        || px_sat(image.get_pixel(x, y).0) < 28)
                {
                    continue;
                }
                image.put_pixel(x, y, Rgb(fill));
            }
        }
        for (i, pixel) in image.pixels_mut().enumerate() {
            if protection[i] & 2 != 0 || self.protects(i % w as usize, i / w as usize) {
                *pixel = *self.source.get_pixel(i as u32 % w, i as u32 / w);
            }
        }
    }

    /// A value-box prediction is not permission to repaint its neutral background or
    /// frame. Separate ink components and reject long structural strokes first.
    fn clean_dynamic_ink(
        &self,
        image: &mut RgbImage,
        pixels: &[usize],
        bounds: (u32, u32, u32, u32),
        fill: [u8; 3],
        protection: &[u8],
    ) {
        let (x0, y0, x1, y1) = bounds;
        let (width, height) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let w = image.width() as usize;
        let mut candidate = vec![false; width * height];
        for &i in pixels {
            candidate[(i / w - y0 as usize) * width + (i % w - x0 as usize)] = true;
        }
        let eligible = |i: usize| {
            protection[i] == 0 && !self.confirmed_dynamic[i] && !self.protects(i % w, i / w)
        };
        let global = |i: usize| (i / width + y0 as usize) * w + i % width + x0 as usize;
        let dark = |i: usize| {
            let g = global(i);
            eligible(g)
                && luma(image.get_pixel((g % w) as u32, (g / w) as u32).0)
                    <= luma(fill).saturating_sub(36)
        };
        let mut visited = vec![false; candidate.len()];
        let mut structural = super::mark_long_lines(
            image,
            super::BgPlane {
                cx: 0.,
                cy: 0.,
                mean: fill.map(f32::from),
                gx: [0.; 3],
                gy: [0.; 3],
            },
            // mark_long_lines measures RGB distance and applies a 0.72 factor.
            // Match the 36-luma seed floor so a neutral field/canvas transition
            // cannot bridge an isolated digit into a falsely protected long line.
            88.,
            (x0 as usize, y0 as usize, x1 as usize, y1 as usize),
            (width.min(height.saturating_mul(2)).max(1), height.max(1)),
            &[], // This path uses the per-pixel protection map above.
        );
        let mut erase = Vec::new();
        for seed in 0..candidate.len() {
            if !candidate[seed] || visited[seed] || !dark(seed) {
                continue;
            }
            let mut queue = VecDeque::from([seed]);
            let mut component = Vec::new();
            visited[seed] = true;
            let (mut bx0, mut by0, mut bx1, mut by1) = (width, height, 0, 0);
            let mut rows = vec![0usize; height];
            let mut cols = vec![0usize; width];
            while let Some(i) = queue.pop_front() {
                let (x, y) = (i % width, i / width);
                component.push(i);
                rows[y] += 1;
                cols[x] += 1;
                bx0 = bx0.min(x);
                by0 = by0.min(y);
                bx1 = bx1.max(x + 1);
                by1 = by1.max(y + 1);
                for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                    for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                        let next = ny * width + nx;
                        if candidate[next] && !visited[next] && dark(next) {
                            visited[next] = true;
                            queue.push_back(next);
                        }
                    }
                }
            }
            let (bw, bh) = (bx1 - bx0, by1 - by0);
            let long_row = rows.iter().copied().max().unwrap_or(0);
            let long_col = cols.iter().copied().max().unwrap_or(0);
            let line = bw > (bh * 8).max(24)
                || bh > (bw * 10).max(24)
                || (long_row >= 30 && long_row * 4 >= bw * 3)
                || (long_col >= 48 && long_col * 4 >= bh * 3);
            if line {
                for &i in &component {
                    let (x, y) = (i % width, i / width);
                    for ny in y.saturating_sub(2)..=(y + 2).min(height - 1) {
                        for nx in x.saturating_sub(2)..=(x + 2).min(width - 1) {
                            structural[ny * width + nx] = true;
                        }
                    }
                }
            } else {
                erase.extend(component);
            }
        }
        for i in erase {
            let (x, y) = (i % width, i / width);
            for ny in y.saturating_sub(2)..=(y + 2).min(height - 1) {
                for nx in x.saturating_sub(2)..=(x + 2).min(width - 1) {
                    let local = ny * width + nx;
                    if !candidate[local] || structural[local] {
                        continue;
                    }
                    let g = global(local);
                    if eligible(g)
                        && luma(image.get_pixel((g % w) as u32, (g / w) as u32).0)
                            < luma(fill).saturating_sub(12)
                    {
                        image.put_pixel((g % w) as u32, (g / w) as u32, Rgb(fill));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Region, Source};
    #[test]
    fn value_box_cleanup_preserves_frames_and_neutral_field_backgrounds() {
        for partial_frame in [false, true] {
            let mut source = RgbImage::from_pixel(200, 100, Rgb([192; 3]));
            for y in 21..35 {
                for x in 21..71 {
                    source.put_pixel(
                        x,
                        y,
                        Rgb(if x == 21 || x == 70 || y == 21 || y == 34 {
                            [120; 3]
                        } else {
                            [221; 3]
                        }),
                    );
                }
            }
            for y in 24..30 {
                for x in 40..45 {
                    source.put_pixel(x, y, Rgb([20; 3]));
                }
            }
            let mut map = HmiSegMap {
                width: 200,
                height: 100,
                class_ids: vec![0; 20000],
                confidences: vec![0.; 20000],
            };
            let (x0, y0, x1, y1) = if partial_frame {
                (40, 19, 62, 23)
            } else {
                (20, 20, 72, 36)
            };
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = y * 200 + x;
                    map.class_ids[i] = 3;
                    map.confidences[i] = 0.99;
                }
            }
            let layer = Layer {
                map: Arc::new(map),
                source: source.clone(),
                threshold: 0.65,
                confirmed_dynamic: vec![false; 20000],
            };
            let mut cleaned = source.clone();
            layer.apply(
                &mut cleaned,
                &Page::new(0, "screen".into(), Source::Image("unused.png".into())),
                &Settings::default(),
            );
            assert_eq!(
                cleaned.get_pixel(41, 26).0,
                if partial_frame { [20; 3] } else { [221; 3] }
            );
            for y in 0..100 {
                for x in 0..200 {
                    if !(40..45).contains(&x) || !(24..30).contains(&y) {
                        assert_eq!(
                            cleaned.get_pixel(x, y),
                            source.get_pixel(x, y),
                            "Frame/background changed at {x},{y}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn static_restoration_uses_post_denoise_pixels() {
        let mut source = RgbImage::from_pixel(100, 60, Rgb([192; 3]));
        source.put_pixel(20, 20, Rgb([20; 3]));
        let mut layer = Layer::static_test_prediction(&source, BoxN::default());
        let mut filtered = source;
        filtered.put_pixel(20, 20, Rgb([40; 3]));
        layer.set_cleanup_source(&filtered);
        filtered.put_pixel(20, 20, Rgb([192; 3]));
        layer.apply(
            &mut filtered,
            &Page::new(0, "screen".into(), Source::Image("unused.png".into())),
            &Settings::default(),
        );
        assert_eq!(filtered.get_pixel(20, 20).0, [40; 3]);
    }
    #[test]
    fn static_mask_protects_pixels_inside_an_ocr_removal_box() {
        let mut source = RgbImage::from_pixel(200, 100, Rgb([217; 3]));
        // A static symbol and a separate reading share an oversized OCR rectangle.
        for left in [45, 80] {
            for y in 40..55 {
                for x in left..left + 12 {
                    if !(left + 3..left + 9).contains(&x) || !(43..52).contains(&y) {
                        source.put_pixel(x, y, Rgb([24; 3]));
                    }
                }
            }
        }
        let mut map = HmiSegMap {
            width: 200,
            height: 100,
            class_ids: vec![0; 20000],
            confidences: vec![0.; 20000],
        };
        for y in 40..55 {
            for x in 45..57 {
                let i = (y * 200 + x) as usize;
                map.class_ids[i] = 6;
                map.confidences[i] = 0.99;
            }
        }
        let layer = Layer {
            map: Arc::new(map),
            source: source.clone(),
            threshold: 0.65,
            confirmed_dynamic: vec![false; 20000],
        };
        let target = BoxN {
            x: 40. / 200.,
            y: 35. / 100.,
            w: 60. / 200.,
            h: 30. / 100.,
        };
        let mut heuristic = source.clone();
        super::super::remove_ink_with_protection(&mut heuristic, target, &[], &[], &[], None);
        assert_eq!(heuristic.get_pixel(46, 47).0, [217; 3]);
        assert_eq!(heuristic.get_pixel(81, 47).0, [217; 3]);
        let mut collaborative = source;
        super::super::remove_ink_with_protection(
            &mut collaborative,
            target,
            &[],
            &[],
            &[],
            Some(&layer),
        );
        assert_eq!(collaborative.get_pixel(46, 47).0, [24; 3]);
        assert_eq!(collaborative.get_pixel(81, 47).0, [217; 3]);
    }

    fn fixture() -> (Layer, RgbImage, Page) {
        let source = RgbImage::from_pixel(100, 60, Rgb([192; 3]));
        let map = HmiSegMap {
            width: 100,
            height: 60,
            class_ids: vec![0; 6000],
            confidences: vec![0.; 6000],
        };
        let page = Page::new(0, "test".into(), Source::Image("test.png".into()));
        (
            Layer {
                map: Arc::new(map),
                source: source.clone(),
                threshold: 0.65,
                confirmed_dynamic: vec![false; 6000],
            },
            source,
            page,
        )
    }
    #[test]
    fn unchecked_numeric_candidates_and_protection_crossing_crop_stay_preserved() {
        for partial_protection in [false, true] {
            let (mut layer, mut image, mut page) = fixture();
            for y in 20..30 {
                for x in 10..30 {
                    let i = y * 100 + x;
                    let map = Arc::get_mut(&mut layer.map).unwrap();
                    map.class_ids[i] = 3;
                    map.confidences[i] = 0.99;
                    image.put_pixel(x as u32, y as u32, Rgb([20; 3]));
                }
            }
            layer.source = image.clone();
            page.regions.push(Region {
                manual: partial_protection,
                remove: false,
                numeric_only: !partial_protection,
                number_bbox: None,
                confidence: Some(0.6),
                independently_confirmed: false,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
                text: "28".into(),
                rect: if partial_protection {
                    BoxN::default()
                } else {
                    BoxN {
                        x: 0.1,
                        y: 1. / 3.,
                        w: 0.2,
                        h: 1. / 6.,
                    }
                },
                kind: if partial_protection {
                    Kind::Protect
                } else {
                    Kind::Value
                },
            });
            if partial_protection {
                page.crop = BoxN {
                    x: 0.2,
                    y: 0.2,
                    w: 0.5,
                    h: 0.5,
                };
            }
            layer.apply(&mut image, &page, &Settings::default());
            assert!(
                image == layer.source,
                "NN must honor unchecked values and visible portions of protected areas"
            );
        }
    }
    #[test]
    fn model_cleanup_respects_flags_static_pixels_and_manual_keep() {
        let (mut layer, mut image, mut page) = fixture();
        let map = Arc::get_mut(&mut layer.map).unwrap();
        for y in 20..30 {
            for x in 10..30 {
                let i = y * 100 + x;
                map.class_ids[i] = 3;
                map.confidences[i] = 0.95;
                image.put_pixel(x as u32, y as u32, Rgb([20; 3]));
            }
        }
        map.class_ids[22 * 100 + 15] = 2; // static unit inside the dynamic box
        layer.source = image.clone();
        let settings = Settings::default();
        layer.apply(&mut image, &page, &settings);
        assert_eq!(image.get_pixel(15, 22).0, [20; 3]);
        assert_eq!(image.get_pixel(20, 25).0, [192; 3]);
        image = layer.source.clone();
        layer.apply(
            &mut image,
            &page,
            &Settings {
                remove_values: false,
                ..settings.clone()
            },
        );
        assert!(
            image == layer.source,
            "Disabling value removal must preserve the whole box"
        );
        page.regions.push(Region {
            manual: true,
            remove: false,
            numeric_only: true,
            number_bbox: None,
            confidence: None,
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "28".into(),
            rect: BoxN {
                x: 0.1,
                y: 0.3,
                w: 0.2,
                h: 0.3,
            },
            kind: Kind::Value,
        });
        layer.apply(&mut image, &page, &settings);
        assert!(
            image == layer.source,
            "A manual keep decision must override model dynamic classes"
        );
    }
    #[test]
    fn confirmed_ocr_and_alarm_cleanup_are_not_undone_by_a_static_model_prediction() {
        let (mut layer, mut image, mut page) = fixture();
        image.put_pixel(20, 25, Rgb([20; 3]));
        image.put_pixel(40, 25, Rgb([238, 49, 36]));
        layer.source = image.clone();
        let map = Arc::get_mut(&mut layer.map).unwrap();
        for i in [25 * 100 + 20, 25 * 100 + 40] {
            map.class_ids[i] = 6;
            map.confidences[i] = 0.99;
        }
        page.regions.push(Region {
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "28".into(),
            rect: BoxN {
                x: 0.18,
                y: 0.38,
                w: 0.05,
                h: 0.08,
            },
            kind: Kind::Value,
        });
        let settings = Settings::default();
        layer.confirm_ocr_removals(&page, &settings);
        image.put_pixel(20, 25, Rgb([192; 3]));
        let before = layer.snapshot(&image, None);
        image.put_pixel(40, 25, Rgb([192; 3]));
        layer.confirm_snapshot(before, &image);
        layer.apply(&mut image, &page, &settings);
        assert_eq!(image.get_pixel(20, 25).0, [192; 3]);
        assert_eq!(image.get_pixel(40, 25).0, [192; 3]);
    }
    #[test]
    fn value_switch_overrides_a_model_that_misclassifies_readings_as_modes() {
        let (mut layer, mut image, mut page) = fixture();
        let map = Arc::get_mut(&mut layer.map).unwrap();
        for y in 20..25 {
            for x in 20..25 {
                let i = y * 100 + x;
                map.class_ids[i] = 4;
                map.confidences[i] = 0.99;
                image.put_pixel(x as u32, y as u32, Rgb([20; 3]));
            }
        }
        layer.source = image.clone();
        page.regions.push(Region {
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "28".into(),
            rect: BoxN {
                x: 0.18,
                y: 0.3,
                w: 0.1,
                h: 0.15,
            },
            kind: Kind::Value,
        });
        layer.apply(
            &mut image,
            &page,
            &Settings {
                remove_values: false,
                ..Settings::default()
            },
        );
        assert!(
            image == layer.source,
            "Mode cleanup must preserve recognized values when value removal is off"
        );
    }
    #[test]
    fn already_cleared_fields_keep_a_uniform_local_background_without_ghost_digits() {
        let (mut layer, mut image, mut page) = fixture();
        let map = Arc::get_mut(&mut layer.map).unwrap();
        for y in 20..30 {
            for x in 10..30 {
                let i = y * 100 + x;
                map.class_ids[i] = 3;
                map.confidences[i] = 0.99;
                image.put_pixel(x as u32, y as u32, Rgb([221; 3]));
            }
        }
        for y in 22..27 {
            for x in 16..20 {
                map.class_ids[y * 100 + x] = 1;
                image.put_pixel(x as u32, y as u32, Rgb([20; 3]));
            }
        }
        layer.source = image.clone();
        page.regions.push(Region {
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "28".into(),
            rect: BoxN {
                x: 0.16,
                y: 0.35,
                w: 0.06,
                h: 0.15,
            },
            kind: Kind::Value,
        });
        let settings = Settings::default();
        layer.confirm_ocr_removals(&page, &settings);
        for y in 20..30 {
            for x in 10..30 {
                image.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        layer.apply(&mut image, &page, &settings);
        for y in 20..30 {
            for x in 10..30 {
                assert_eq!(image.get_pixel(x, y).0, [221; 3]);
            }
        }
    }
    #[test]
    fn model_can_clean_a_missed_reading_in_a_partially_cleaned_field() {
        let (mut layer, mut image, mut page) = fixture();
        let map = Arc::get_mut(&mut layer.map).unwrap();
        for y in 20..30 {
            for x in 10..30 {
                let i = y * 100 + x;
                map.class_ids[i] = 3;
                map.confidences[i] = 0.99;
                image.put_pixel(x as u32, y as u32, Rgb([221; 3]));
            }
        }
        image.put_pixel(13, 24, Rgb([20; 3]));
        image.put_pixel(26, 24, Rgb([20; 3]));
        map.class_ids[24 * 100 + 13] = 1;
        layer.source = image.clone();
        page.regions.push(Region {
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "28".into(),
            rect: BoxN {
                x: 0.12,
                y: 0.35,
                w: 0.04,
                h: 0.12,
            },
            kind: Kind::Value,
        });
        let settings = Settings::default();
        layer.confirm_ocr_removals(&page, &settings);
        image.put_pixel(13, 24, Rgb([221; 3]));
        layer.apply(&mut image, &page, &settings);
        assert_eq!(image.get_pixel(13, 24).0, [221; 3]);
        assert_eq!(image.get_pixel(26, 24).0, [221; 3]);
    }
    #[test]
    fn numeric_candidates_are_not_erased_as_mode_badges() {
        let (mut layer, mut image, mut page) = fixture();
        let map = Arc::get_mut(&mut layer.map).unwrap();
        for y in 20..25 {
            for x in 20..25 {
                let i = y * 100 + x;
                map.class_ids[i] = 4;
                map.confidences[i] = 0.99;
                image.put_pixel(x as u32, y as u32, Rgb([20; 3]));
            }
        }
        layer.source = image.clone();
        page.regions.push(Region {
            manual: false,
            remove: false,
            numeric_only: true,
            number_bbox: None,
            confidence: Some(0.9),
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "4".into(),
            rect: BoxN {
                x: 0.18,
                y: 0.3,
                w: 0.1,
                h: 0.15,
            },
            kind: Kind::Value,
        });
        layer.apply(&mut image, &page, &Settings::default());
        assert!(
            image == layer.source,
            "A disputed numeric/valve candidate is not a confirmed mode badge"
        );
    }
    #[test]
    fn mode_and_alarm_predictions_require_semantic_confirmation() {
        let (mut layer, mut image, mut page) = fixture();
        let map = Arc::get_mut(&mut layer.map).unwrap();
        for y in 10..15 {
            for x in 10..15 {
                let i = y * 100 + x;
                map.class_ids[i] = 4;
                map.confidences[i] = 0.7;
                image.put_pixel(x as u32, y as u32, Rgb([10; 3]));
            }
        }
        for y in 20..25 {
            for x in 20..25 {
                let i = y * 100 + x;
                map.class_ids[i] = 5;
                map.confidences[i] = 0.95;
                image.put_pixel(x as u32, y as u32, Rgb([238, 49, 36]));
            }
        }
        layer.source = image.clone();
        layer.apply(
            &mut image,
            &page,
            &Settings {
                remove_colored_borders: false,
                ..Settings::default()
            },
        );
        assert!(image == layer.source);
        page.regions.push(Region {
            manual: true,
            remove: true,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "ALM".into(),
            rect: BoxN {
                x: 0.2,
                y: 20. / 60.,
                w: 0.05,
                h: 5. / 60.,
            },
            kind: Kind::Status,
        });
        layer.apply(&mut image, &page, &Settings::default());
        assert_eq!(image.get_pixel(12, 12).0, [10; 3]);
        assert_eq!(image.get_pixel(22, 22).0, [192; 3]);
    }
}

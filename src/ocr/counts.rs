//! Counter captions are often short enough vertically that the detector
//! crops off the I. Only a full reread of the source can restore the word.
//! A caption is static. Never change the neighboring count or a MOS badge.
use super::*;
use crate::domain_profile::MOS;

fn candidate(d: &Detection) -> bool {
    static CAPTION: OnceLock<Regex> = OnceLock::new();
    d.engine == Engine::Paddle
        && d.confidence >= 0.8
        && CAPTION
            .get_or_init(|| Regex::new(r"^\s+ACT[A-Z]{1,4}E\s+COUNT\s*:?$").unwrap())
            .is_match(d.text.trim().strip_prefix(MOS).unwrap_or_default())
}

fn consensus<'a>(a: &'a [Detection], b: &[Detection]) -> Option<&'a Detection> {
    let ([raw], [scaled]) = (a, b) else {
        return None;
    };
    (raw.confidence >= 0.95
        && scaled.confidence >= 0.95
        && raw.text.trim() == scaled.text.trim()
        && matches!(
            raw.text.trim().strip_prefix(MOS),
            Some(" ACTIVE COUNT :" | " ACTIVE COUNT:" | " ACTIVE COUNT")
        ))
    .then_some(raw)
}

pub(super) fn verify(
    models: &Path,
    rgb: &RgbImage,
    detections: &mut Vec<Detection>,
    cancel: &AtomicBool,
) -> Result<()> {
    let (w, h) = rgb.dimensions();
    let mut seen: Vec<BoxN> = vec![];
    let mut verified = vec![];
    for d in detections.iter().filter(|d| candidate(d)) {
        check_cancel(cancel)?;
        let (x, y, r, b) = d.rect.to_pixel_rect(w, h);
        let height = b - y;
        if !(10..=120).contains(&height)
            || !(height * 6..=height * 16).contains(&(r - x))
            || seen.iter().any(|s| s.iou(d.rect) >= 0.8)
        {
            continue;
        }
        ensure!(seen.len() < 64, "Limite de legendas de contadores atingido");
        seen.push(d.rect);
        let pad = height / 4;
        let left = x.saturating_sub(pad);
        let top = y.saturating_sub(height / 3);
        let right = (r + pad).min(w);
        let bottom = (b + height / 3).min(h);
        let patch =
            image::imageops::crop_imm(rgb, left, top, right - left, bottom - top).to_image();
        let mut high = image::imageops::resize(
            &patch,
            patch.width() * 2,
            patch.height() * 2,
            image::imageops::FilterType::CatmullRom,
        );
        for p in high.pixels_mut() {
            p.0 = if crate::pixel_ops::luma(p.0) < 120 {
                [0; 3]
            } else {
                [255; 3]
            };
        }
        let whole = [BoxN::default()];
        let raw = paddle::lines_cancellable(models, &patch, &whole, cancel)?;
        let scaled = paddle::lines_cancellable(models, &high, &whole, cancel)?;
        if let Some(line) = consensus(&raw, &scaled) {
            let mut replacement = d.clone();
            replacement.text = line.text.trim().to_owned();
            replacement.char_boxes.clear();
            replacement.confidence = line.confidence.min(scaled[0].confidence);
            verified.push(replacement);
        }
    }
    if !verified.is_empty() {
        detections.retain(|d| !candidate(d) || !verified.iter().any(|v| v.rect.iou(d.rect) >= 0.8));
        detections.extend(verified);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_partial_counter_caption_is_only_a_request_for_another_reading() {
        let mut d = Detection {
            text: "MOS ACTVE COUNT".into(),
            rect: BoxN::default(),
            char_boxes: vec![],
            engine: Engine::Paddle,
            confidence: 0.99,
        };
        assert!(candidate(&d));
        let partial = [d.clone()];
        assert!(consensus(&partial, &partial).is_none());
        d.text = "MOS".into();
        assert!(!candidate(&d));
        d.text = "MOS ACTIVE COUNT :".into();
        d.engine = Engine::LineRecognition;
        let complete = [d.clone()];
        assert!(consensus(&complete, &partial).is_none());
        assert!(consensus(&complete, &complete).is_some());
        d.confidence = 0.94;
        assert!(consensus(&complete, &[d]).is_none());
    }
}

//! Preserve a heading even when a native OCR tile boundary splits a long text line.
use super::*;

pub(super) fn fallback_title(image: &RgbImage, canvas_top: u32) -> Option<BoxN> {
    let (width, height) = image.dimensions();
    if canvas_top == 0 || width < 100 || height < 100 {
        return None;
    }
    let tone = crate::cv::Tone::new(image);
    let scale = crate::cv::Scale::for_viewport(width as usize, height as usize);
    let gap_limit = scale.pixels(2.) as u32;
    let minimum_height = (height / 150).max(3);
    let minimum_ink = (width / 250).max(3);
    let left = width / 10;
    let right = width * 85 / 100;
    let mut bands = Vec::new();
    let mut active: Option<(u32, u32, u32, u32)> = None;
    for y in 0..canvas_top.min(height) {
        let mut count = 0;
        let mut x0 = right;
        let mut x1 = left;
        for x in left..right {
            let pixel = image.get_pixel(x, y).0;
            if tone.luma(pixel) <= 120 && px_sat(pixel) <= 45 {
                count += 1;
                x0 = x0.min(x);
                x1 = x1.max(x + 1);
            }
        }
        if count >= minimum_ink {
            let band = active.get_or_insert((y, y + 1, x0, x1));
            band.1 = y + 1;
            band.2 = band.2.min(x0);
            band.3 = band.3.max(x1);
        } else if active.is_some_and(|(_, bottom, _, _)| y >= bottom + gap_limit) {
            bands.push(active.take().unwrap());
        }
    }
    if let Some(band) = active {
        bands.push(band);
    }
    bands
        .into_iter()
        .filter(|&(top, bottom, x0, x1)| bottom - top >= minimum_height && x1 - x0 >= width / 10)
        .max_by_key(|&(top, bottom, _, _)| bottom - top)
        .map(|(top, bottom, x0, x1)| BoxN {
            x: x0 as f32 / width as f32,
            y: top as f32 / height as f32,
            w: (x1 - x0) as f32 / width as f32,
            h: (bottom - top) as f32 / height as f32,
        })
}

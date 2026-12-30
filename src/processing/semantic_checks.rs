//! Independent semantic checks on the cleaned native plane. Evidence is
//! measured from the input, never from the candidate's removal flags.
use super::*;
use crate::model::ReviewChoice;
use crate::processing::residual_fields::{chamber, state};

#[derive(Default)]
pub(super) struct Reference {
    residuals: Vec<(u64, bool)>,
    missing: Vec<u64>,
    percent: Vec<u64>,
}

fn percent_only(src: &RgbImage, out: &RgbImage, (l, t, r, b): (u32, u32, u32, u32)) -> bool {
    let g = b - t;
    if g < 10 || r - l < g || r - l > g * 3 {
        return false;
    }
    let dark = |img: &RgbImage, x, y| luma(img.get_pixel(x, y).0) < 105;
    // Restrict the projection to the glyph body, above the adjacent valve rim.
    let ink = |x| (t + g / 7..b - g / 5).any(|y| dark(src, x, y));
    let Some(start) = (l..r).find(|&x| ink(x)) else {
        return false;
    };
    let Some(stop) = (start..r).find(|&x| !ink(x)) else {
        return false;
    };
    let Some(unit) = (stop..r).find(|&x| ink(x)) else {
        return false;
    };
    if stop - start < g / 4 || stop - start > g * 3 / 4 || r - unit < g / 2 {
        return false;
    }
    let mut counted = 0;
    for y in t + g / 7..b - g / 5 {
        if (start..stop).any(|x| dark(out, x, y)) {
            return false;
        }
        for x in unit..r {
            if dark(src, x, y) {
                if !dark(out, x, y) {
                    return false;
                }
                counted += 1;
            }
        }
    }
    counted > g
}
impl Reference {
    pub(super) fn inspect(src: &RgbImage, out: &RgbImage, page: &Page, s: &Settings) -> Self {
        let (w, h) = src.dimensions();
        let mut proof = Self::default();
        for r in &page.regions {
            if r.manual || r.review_choice == Some(ReviewChoice::Pending) {
                continue;
            }
            let Some(rect) = r.rect.clipped_local(page.crop) else {
                continue;
            };
            let bb = rect.to_pixel_rect(w, h);
            let (l, t, right, b) = bb;
            if b - t < 4 || b - t > 160 || right - l > 1600 {
                continue;
            }
            if s.remove_values
                && r.kind == Kind::Label
                && matches!(r.text.as_str(), "0.%" | "0,%" | "0%")
                && percent_only(src, out, bb)
            {
                proof.percent.push(r.uid);
            }
            if s.remove_dynamic_status
                && r.confidence.unwrap_or(0.) >= 0.85
                && state(&r.text)
                && r.review_choice != Some(ReviewChoice::Keep)
                && !limits::blocked(page, src, bb)
            {
                if let Some((a, u, c, d)) = chamber(src, bb) {
                    let pad = (d - u) / 8;
                    let mut ink = 0;
                    let mut left = 0;
                    for y in t.max(u + pad)..b.min(d - pad) {
                        for x in l.max(a + pad)..right.min(c - pad) {
                            if luma(src.get_pixel(x, y).0) < 130 {
                                ink += 1;
                                if luma(out.get_pixel(x, y).0) < 150 {
                                    left += 1;
                                }
                            }
                        }
                    }
                    if ink >= 12 && left >= 8 && left * 5 >= ink {
                        proof.residuals.push((r.uid, true));
                    }
                }
            }
            let alarm = matches!(r.kind, Kind::ActiveAlarm | Kind::Alarm)
                && matches!(r.text.trim(), "L" | "LL" | "H" | "HH");
            let caption = crate::ocr::printed::identify(src, r, page.crop);
            let printed = caption.is_some();
            if alarm || printed {
                let (a, u, c, d) = caption.map_or(bb, |v| v.ink);
                let mut original = 0;
                let mut kept = 0;
                for y in u..d {
                    for x in a..c {
                        let rgb = src.get_pixel(x, y).0;
                        let ink = if printed {
                            crate::ocr::printed::label_ink(rgb) && luma(rgb) <= 139
                        } else {
                            luma(rgb) < 120 && px_sat(rgb) <= 20
                        };
                        if ink {
                            original += 1;
                            if luma(out.get_pixel(x, y).0) < 145 {
                                kept += 1;
                            }
                        }
                    }
                }
                if original >= 8 && kept * 4 < original * 3 {
                    proof.missing.push(r.uid);
                }
            }
        }
        proof
    }
    pub(super) fn apply(self, report: &mut validation::Report) {
        for item in self.residuals {
            if !report.residuals.contains(&item) {
                report.remaining_status += 1;
                report.residuals.push(item);
            }
        }
        report.pending_regions.retain(|&(uid, status, label)| {
            if !status && label && self.percent.contains(&uid) {
                report.labels -= 1;
                false
            } else {
                true
            }
        });
        report.missing_captions = self.missing;
    }
}
#[cfg(test)]
#[test]
fn retained_percent_must_not_excuse_a_partial_digit_or_an_erased_unit() {
    let mut src = RgbImage::from_pixel(33, 21, Rgb([192; 3]));
    for y in 4..16 {
        for x in (2..11).chain(15..29) {
            src.put_pixel(x, y, Rgb([0; 3]));
        }
    }
    let mut out = src.clone();
    let area = (0, 0, 32, 20);
    assert!(!percent_only(&src, &out, area));
    for y in 4..16 {
        for x in 2..11 {
            out.put_pixel(x, y, Rgb([192; 3]));
        }
    }
    assert!(percent_only(&src, &out, area));
    out.put_pixel(25, 10, Rgb([192; 3]));
    assert!(!percent_only(&src, &out, area));
}

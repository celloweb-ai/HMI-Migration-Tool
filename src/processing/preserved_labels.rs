//! Recovery for printed labels classified before the current OCR policy.
//! Always use source glyphs. A box can overlap an adjacent value or frame.
use crate::model::{Kind, Page, Settings};
use crate::ocr::printed;
use image::{GrayImage, Luma, RgbImage};
use std::borrow::Cow;

pub(super) fn classify(source: &RgbImage, page: &mut Cow<'_, Page>) {
    for i in 0..page.regions.len() {
        let region = &page.regions[i];
        if region.kind != Kind::Label {
            if let Some(caption) = printed::identify(source, region, page.crop) {
                caption.assign(&mut page.to_mut().regions[i]);
            }
        }
    }
}

pub(super) fn apply(
    source: &RgbImage,
    image: &mut RgbImage,
    mask: &mut GrayImage,
    page: &Page,
    settings: &Settings,
) {
    if !settings.remove_dynamic_status
        || image.dimensions() != source.dimensions()
        || image.dimensions() != mask.dimensions()
    {
        return;
    }
    for region in &page.regions {
        let Some(caption) = printed::identify(source, region, page.crop) else {
            continue;
        };
        let (l, t, r, b) = caption.ink;
        for y in t..b {
            for x in l..r {
                let ink = *source.get_pixel(x, y);
                if printed::label_ink(ink.0) && mask.get_pixel(x, y)[0] == 0 {
                    image.put_pixel(x, y, ink);
                    mask.put_pixel(x, y, Luma([255]));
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

    fn sample(text: &str, kind: Kind, w: u32) -> Page {
        let mut page = Page::new(0, "captions".into(), Source::Image("unused".into()));
        page.regions.push(Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: 0.25,
                y: 0.25,
                w: w as f32 / 256.,
                h: 0.5,
            },
            number_bbox: None,
            numeric_only: kind == Kind::Value,
            remove: true,
            removal_requested: true,
            independently_confirmed: true,
            confidence: Some(0.99),
            manual: false,
            review_choice: None,
        });
        page
    }

    fn digits(raised: bool, shade: u8) -> RgbImage {
        let mut src = RgbImage::from_pixel(256, 64, Rgb([192; 3]));
        for i in 0..4 {
            let top = if raised && (i == 1 || i == 2) { 27 } else { 22 };
            for x in 0..12 {
                for y in top..42 {
                    if !(3..9).contains(&x) || y < top + 3 || y >= 39 {
                        src.put_pixel(64 + 15 * i + x, y, Rgb([shade; 3]));
                    }
                }
            }
        }
        src
    }

    #[test]
    fn voting_marks_survive_numeric_ocr_without_restoring_real_numbers() {
        for (text, expected) in [("1002", "1oo2"), ("2002", "2oo2")] {
            let page = sample(text, Kind::Value, 60);
            let source = digits(true, 125);
            let mut revised = Cow::Borrowed(&page);
            classify(&source, &mut revised);
            let label = &revised.regions[0];
            assert_eq!(label.text, expected);
            assert_eq!(label.kind, Kind::Label);
            assert!(!label.numeric_only && !label.remove && !label.removal_requested);
            assert_eq!(label.review_choice, Some(ReviewChoice::Keep));
            let mut output = RgbImage::from_pixel(256, 64, Rgb([192; 3]));
            output.put_pixel(63, 22, Rgb([95; 3]));
            let mut mask = GrayImage::new(256, 64);
            mask.put_pixel(64, 22, Luma([255]));
            let settings = Settings {
                remove_dynamic_status: true,
                ..Settings::default()
            };
            let check = |out: &RgbImage| {
                let mut report = super::super::validation::Report::default();
                super::super::semantic_checks::Reference::inspect(
                    &source, out, &revised, &settings,
                )
                .apply(&mut report);
                report.missing_captions
            };
            assert_eq!(check(&output), vec![label.uid]);
            apply(&source, &mut output, &mut mask, &revised, &settings);
            assert!(check(&output).is_empty());
            assert_eq!(output.get_pixel(63, 22).0, [95; 3]);
            assert_eq!(output.get_pixel(64, 22).0, [192; 3]);
            assert_eq!(output.get_pixel(65, 22).0, [125; 3]);
            assert_eq!(mask.get_pixel(65, 22)[0], 255);
            for src in [digits(false, 125), digits(true, 0)] {
                let mut original = page.regions.clone();
                printed::classify(&src, &mut original);
                assert_eq!(original, page.regions);
            }
        }
    }

    #[test]
    fn only_the_printed_alarm_column_is_retained() {
        let mut source = RgbImage::from_pixel(256, 64, Rgb([192; 3]));
        for y in 22..42 {
            for x in 64..164 {
                if (x - 64) % 20 < 5 || (x - 64) % 20 >= 16 || (31..34).contains(&y) {
                    source.put_pixel(x, y, Rgb([125; 3]));
                }
            }
        }
        let mut page = sample("ALARM", Kind::Status, 100);
        printed::classify(&source, &mut page.regions);
        assert!(page.regions[0].remove, "no table walls");
        for y in 10..54 {
            source.put_pixel(56, y, Rgb([0; 3]));
            source.put_pixel(185, y, Rgb([0; 3]));
        }
        let mut dynamic = source.clone();
        for x in 64..164 {
            for y in 22..42 {
                let shade = if source.get_pixel(x, y)[0] == 125 {
                    0
                } else {
                    221
                };
                dynamic.put_pixel(x, y, Rgb([shade; 3]));
            }
        }
        printed::classify(&dynamic, &mut page.regions);
        assert!(page.regions[0].remove, "live alarm in recessed readout");
        printed::classify(&source, &mut page.regions);
        assert_eq!(page.regions[0].kind, Kind::Label);
        assert!(!page.regions[0].remove);
    }
}

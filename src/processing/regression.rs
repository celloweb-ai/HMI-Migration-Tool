use super::*;
use ab_glyph::FontRef;
use imageproc::drawing::{draw_text_mut, text_size};

fn font() -> FontRef<'static> {
    FontRef::try_from_slice(include_bytes!("../../runtime/models/NotoSans-Regular.ttf")).unwrap()
}

#[test]
fn valve_position_status_obeys_both_cleanup_switches_and_manual_keep() {
    let page = Page::new(
        0,
        "valve".into(),
        crate::model::Source::Image("unused.png".into()),
    );
    let mut region = crate::model::Region {
        text: "0%".into(),
        kind: Kind::Status,
        rect: BoxN::default(),
        manual: false,
        remove: true,
        numeric_only: false,
        number_bbox: None,
        confidence: Some(0.99),
        independently_confirmed: true,
    };
    let mut settings = Settings::default();
    assert!(region_is_removable(&region, &page, &settings));
    settings.remove_values = false;
    assert!(!region_is_removable(&region, &page, &settings));
    assert!(region_is_hard_protected(&region, &settings));
    settings.remove_values = true;
    settings.remove_dynamic_status = false;
    assert!(!region_is_removable(&region, &page, &settings));
    settings.remove_dynamic_status = true;
    region.manual = true;
    region.remove = false;
    assert!(!region_is_removable(&region, &page, &settings));
}

#[test]
fn transparent_pixels_are_composited_before_original_preset_rendering() {
    let mut rgba = image::RgbaImage::from_pixel(2, 1, image::Rgba([200, 0, 0, 0]));
    rgba.put_pixel(1, 0, image::Rgba([200, 0, 0, 128]));
    let page = Page::new(
        0,
        "transparent".into(),
        crate::model::Source::Image("unused.png".into()),
    );
    let mut settings = Settings::default();
    settings.apply_preset_original();
    let out = clean(&DynamicImage::ImageRgba8(rgba), &page, &settings);
    assert_eq!(out.get_pixel(0, 0).0, [255; 3]);
    assert_eq!(out.get_pixel(1, 0).0, [227, 127, 127]);
}

#[test]
fn real_glyph_baselines_beside_units_do_not_become_protected_pipes() {
    for size in [18., 36.] {
        let mut source = RgbImage::from_pixel(640, 180, Rgb([221; 3]));
        let (number_width, glyph_height) = text_size(size, &font(), "28");
        let (unit_width, _) = text_size(size, &font(), "DegC");
        draw_text_mut(&mut source, Rgb([20; 3]), 100, 60, size, &font(), "28DegC");
        for x in 30..610 {
            source.put_pixel(x, 130, Rgb([40; 3]));
        }
        let bounds = BoxN {
            x: 100. / 640.,
            y: 60. / 180.,
            w: number_width as f32 / 640.,
            h: glyph_height as f32 / 180.,
        };
        let mut page = Page::new(
            0,
            "Synthetic glyphs".into(),
            crate::model::Source::Image("glyphs.png".into()),
        );
        let value = crate::model::Region {
            manual: false,
            remove: true,
            numeric_only: true,
            number_bbox: Some(bounds),
            confidence: Some(0.99),
            independently_confirmed: true,
            text: "28".into(),
            kind: Kind::Value,
            rect: bounds,
        };
        let unit = crate::model::Region {
            text: "DegC".into(),
            kind: Kind::Unit,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            rect: BoxN {
                x: (100 + number_width) as f32 / 640.,
                w: unit_width as f32 / 640.,
                ..bounds
            },
            ..value.clone()
        };
        page.regions = vec![value, unit];
        let mut settings = Settings::default();
        settings.apply_preset_original();
        settings.remove_values = true;
        let output = clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings);
        let mut original_ink = 0;
        for y in 60..60 + glyph_height {
            for x in 100..100 + number_width {
                original_ink += usize::from(luma(source.get_pixel(x, y).0) < 100);
                assert!(
                    luma(output.get_pixel(x, y).0) >= 210,
                    "residual glyph at size {size}: {x},{y}"
                );
            }
            for x in 100 + number_width..100 + number_width + unit_width {
                assert_eq!(
                    output.get_pixel(x, y),
                    source.get_pixel(x, y),
                    "unit changed"
                );
            }
        }
        assert!(original_ink > 30);
        for x in 30..610 {
            assert_eq!(output.get_pixel(x, 130), source.get_pixel(x, 130));
        }
        settings.remove_units = true;
        let output = clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings);
        for y in 60..60 + glyph_height {
            for x in 100..100 + number_width + unit_width {
                assert!(
                    luma(output.get_pixel(x, y).0) >= 210,
                    "residual value/unit at {size}: {x},{y}"
                );
            }
        }
    }
}

#[test]
fn a_long_heading_is_kept_without_any_ocr_region() {
    let mut source = RgbImage::from_pixel(1600, 900, Rgb([192; 3]));
    for y in 35..90 {
        for x in 0..1600 {
            source.put_pixel(x, y, Rgb([217; 3]));
        }
    }
    draw_text_mut(
        &mut source,
        Rgb([20; 3]),
        230,
        40,
        34.,
        &font(),
        "VISÃO GERAL : SEPARAÇÃO DE GÁS E CONTROLE DE NÍVEL",
    );
    let page = Page::new(
        0,
        "Synthetic heading".into(),
        crate::model::Source::Image("heading.png".into()),
    );
    let (bounds, title_height) = station_bounds_with_title(&source, &page);
    assert!(
        bounds.1 > 0 && bounds.1 <= 45,
        "heading trimmed: {bounds:?}"
    );
    assert!(title_height >= 30);
}

use super::*;

/// Translate intact source coverage by whole pixels. A one-row variation
/// in cell height must not put a letter on the frame after downsampling.
pub(super) fn center(cell: &mut RgbImage, frame: &symbol_catalog::Command, stroke: u32) {
    let (w, h) = cell.dimensions();
    let paper = Rgb(symbol_catalog::Command::BACKGROUND);
    let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            if *cell.get_pixel(x, y) != paper {
                l = l.min(x);
                t = t.min(y);
                r = r.max(x + 1);
                b = b.max(y + 1);
            }
        }
    }
    if l >= r || t >= b || (r - l).max(b - t) + 2 * (stroke + 1) > frame.side {
        return;
    }
    let glyph = imageops::crop_imm(cell, l, t, r - l, b - t).to_image();
    let x = frame.left + (frame.side - glyph.width()) / 2;
    let y = frame.top + (frame.side - glyph.height()) / 2;
    cell.pixels_mut().for_each(|p| *p = paper);
    imageops::replace(cell, &glyph, i64::from(x), i64::from(y));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pump_modes::{ruto_blocks, ModeBlock};

    fn separated_trio(active: bool) -> (Page, RgbImage, ModeBlock) {
        let mut page = Page::new(
            0,
            "pump".into(),
            crate::model::Source::Image("unused".into()),
        );
        for (kind, text, x, y, w, h) in [
            ("Tag", "PBE-1200A", 145, 50, 216, 38),
            ("Value", "0", 343, 195, 27, 30),
            ("Unit", "A", 345, 140, 24, 30),
        ] {
            if active && text == "A" {
                continue;
            }
            page.regions.push(
                serde_json::from_value(serde_json::json!({
                    "kind":kind,"text":text,"confidence":0.99,"remove":false,
                    "rect":{"x":x as f32/640.,"y":y as f32/360.,"w":w as f32/640.,"h":h as f32/360.}
                }))
                .unwrap(),
            );
        }
        let mut img = RgbImage::from_pixel(640, 360, Rgb([192; 3]));
        for j in 0_u32..50 {
            for i in 0_u32..40 {
                let row = (10..40).contains(&j);
                let stem = (7..13).contains(&i);
                let other = (27..33).contains(&i);
                let bar = (7..33).contains(&i);
                let left = if active {
                    if row && (stem || other || (bar && j >= 35)) {
                        if i == 7 {
                            [255, 52, 142]
                        } else if i == 32 {
                            [255, 218, 142]
                        } else {
                            [255; 3]
                        }
                    } else {
                        [255, 0, 0]
                    }
                } else if row
                    && (i.abs_diff(20).abs_diff((j - 10) / 2) <= 3
                        || ((26..30).contains(&j) && (10..30).contains(&i)))
                {
                    [221; 3]
                } else {
                    [128; 3]
                };
                img.put_pixel(338 + i, 130 + j, Rgb(left));
                let right = if row
                    && (stem
                        || (other && j < 24)
                        || (bar && (j < 14 || (24..28).contains(&j)))
                        || (j >= 28 && i.abs_diff(j - 7) <= 2))
                {
                    if active && i == 7 {
                        [128, 146, 179]
                    } else if active && i == 32 {
                        [207, 207, 179]
                    } else {
                        [221; 3]
                    }
                } else {
                    [128; 3]
                };
                img.put_pixel(381 + i, 130 + j, Rgb(right));
                if row && (stem || other || (bar && !(14..36).contains(&j))) {
                    let ink = if active && i == 7 {
                        [0, 75, 136]
                    } else if active && i == 32 {
                        [136, 75, 0]
                    } else {
                        [0; 3]
                    };
                    img.put_pixel(338 + i, 185 + j, Rgb(ink));
                }
            }
        }
        let a = ModeBlock {
            x: 338,
            y: 130,
            width: 40,
            height: 50,
            pitch_x: 0,
            pitch_y: 0,
            count: 1,
            cols: 1,
            mirror_x: false,
        };
        (page, img, a)
    }

    #[test]
    fn ocr_seal_protection_and_rendering_agree_on_mode_evidence() {
        use crate::pump_modes::mode_letter_ids;
        let (mut page, image, _) = separated_trio(true);
        let original = image.clone();
        page.regions[1].uid = crate::model::new_region_id();
        let uid = page.regions[1].uid;
        let mut guarded = page.clone();
        guarded.regions[1].kind = Kind::Unit;

        assert_eq!(
            mode_letter_ids(&image, &page),
            std::collections::HashSet::from([uid])
        );
        normalize_mode_labels(&mut page.regions, &image);
        assert_eq!(page.regions[1].kind, Kind::Label);
        assert_eq!(page.regions[1].text, "0");
        assert_eq!(
            mode_letter_ids(&image, &page),
            std::collections::HashSet::from([uid])
        );
        assert_eq!(CommandCells::capture(&image, &page).cells.len(), 3);

        assert!(mode_letter_ids(&image, &guarded).is_empty());
        normalize_mode_labels(&mut guarded.regions, &image);
        assert_eq!(guarded.regions[1].kind, Kind::Unit);
        assert_eq!(image, original);
    }

    #[test]
    fn chromatic_trio_preserves_subpixel_letters_and_rejects_foreign_ink() {
        let (mut page, img, _) = separated_trio(true);
        let mut out = img.clone();
        let cells = CommandCells::capture(&img, &page);
        assert_eq!(cells.cells.len(), 3);
        cells.apply(&mut out);
        assert_eq!(out.get_pixel(338, 130).0, [192; 3]);
        assert_eq!(out.get_pixel(345, 145).0, [119; 3]);
        assert_eq!(out.get_pixel(346, 145).0, [0; 3]);
        assert_eq!(out.get_pixel(389, 145).0, [0; 3]);
        for j in 185..235 {
            for i in 338..421 {
                assert_eq!(out.get_pixel(i, j), img.get_pixel(i, j));
            }
        }
        for (x, y, p) in [
            (350, 148, [12, 255, 0]),
            (400, 152, [244, 190, 207]),
            (400, 209, [12; 3]),
        ] {
            let mut invalid = img.clone();
            invalid.put_pixel(x, y, Rgb(p));
            assert!(ModeBlock::trio(&invalid, 338, 130, 40, 50).is_none());
        }
        for kind in [Kind::Alarm, Kind::Protect, Kind::Unit] {
            page.regions[1].kind = kind;
            assert!(ruto_blocks(&img, &page).is_empty());
        }
    }

    #[test]
    fn neutral_mirrored_trio_recovers_l_initially_classified_as_alarm() {
        let (mut page, mut img, _) = separated_trio(false);
        let left = &mut page.regions[2];
        left.text = "L".into();
        left.kind = Kind::Alarm;
        left.review_choice = Some(crate::model::ReviewChoice::Keep);
        left.rect.x = 299. / 640.;
        left.rect.w = 38. / 640.;
        for y in 0..50 {
            for x in 0..40 {
                let row = (10..40).contains(&y);
                let stem = (7..13).contains(&x);
                let foot = y >= 35 && (7..33).contains(&x);
                let ink = row && (stem || foot);
                if x < 39 {
                    let gray = if ink { 221 } else { 128 };
                    img.put_pixel(299 + x, 130 + y, Rgb([gray; 3]));
                }
                let v = if ink || row && (27..33).contains(&x) {
                    255
                } else {
                    0
                };
                img.put_pixel(338 + x, 130 + y, Rgb([255, v, v]));
                img.put_pixel(381 + x, 130 + y, Rgb([192; 3]));
            }
        }
        let mut guarded = page.clone();
        guarded.regions[2].kind = Kind::Protect;
        assert!(ruto_blocks(&img, &guarded).is_empty());
        let cells = CommandCells::capture(&img, &page);
        assert_eq!(cells.cells.len(), 3);
        let mut out = img.clone();
        cells.apply(&mut out);
        for y in 130..235 {
            for x in 298..378 {
                let p = img.get_pixel(x, y).0;
                let wanted = match p {
                    [128, 128, 128] | [255, 0, 0] => [192; 3],
                    [221, 221, 221] | [255, 255, 255] => [0; 3],
                    _ => p,
                };
                assert_eq!(out.get_pixel(x, y).0, wanted, "({x},{y})");
            }
        }
        normalize_mode_labels(&mut page.regions, &img);
        assert_eq!(page.regions[2].kind, Kind::Label);
        assert_eq!(page.regions[1].kind, Kind::Label);
    }

    #[test]
    fn isolated_a_needs_complete_r_and_loop_to_form_a_trio() {
        let (mut page, img, a) = separated_trio(false);
        page.regions[2].review_choice = Some(crate::model::ReviewChoice::Keep);
        assert!(a.adjacent_ar_over_o(&img, &page).is_some());
        let cells = CommandCells::capture(&img, &page);
        assert_eq!(cells.cells.len(), 3);
        let mut out = img.clone();
        cells.apply(&mut out);
        assert_eq!(out.get_pixel(338, 130).0, [192; 3]);
        assert_eq!(out.get_pixel(389, 145).0, [0; 3]);
        assert_eq!(out.get_pixel(405, 205).0, [192; 3]);
        for (x, y) in [(358, 210), (405, 205), (379, 150)] {
            let mut invalid = img.clone();
            invalid.put_pixel(x, y, Rgb([0; 3]));
            assert!(a.adjacent_ar_over_o(&invalid, &page).is_none());
        }
        let mut no_leg = img.clone();
        for j in 159..170 {
            for i in 396..421 {
                no_leg.put_pixel(i, j, Rgb([128; 3]));
            }
        }
        assert!(a.adjacent_ar_over_o(&no_leg, &page).is_none());
        page.regions[1].manual = true;
        assert!(a.adjacent_ar_over_o(&img, &page).is_none());
    }

    #[test]
    fn narrow_ar_companion_requires_a_clean_outer_margin() {
        let (_, mut img, a) = separated_trio(false);
        let pair = ModeBlock {
            pitch_x: 43,
            count: 2,
            cols: 2,
            ..a
        };
        for j in 130..180 {
            img.put_pixel(420, j, Rgb([192; 3]));
        }
        assert!(pair.ar_over_o(&img).is_some());
        for (x, p) in [(420, [0; 3]), (419, [221; 3])] {
            let mut invalid = img.clone();
            invalid.put_pixel(x, 150, Rgb(p));
            assert!(pair.ar_over_o(&invalid).is_none());
        }
    }

    #[test]
    fn gray_ar_over_o_uses_original_canvas_and_keeps_the_unboxed_loop() {
        let mut page = Page::new(
            0,
            "pump".into(),
            crate::model::Source::Image("unused".into()),
        );
        for (kind, text, x, y, w, h, score) in [
            ("Tag", "PBE-1200A", 145, 50, 216, 38, 0.99),
            ("Label", "A R", 336, 130, 83, 46, 0.79),
            ("Value", "0", 343, 187, 27, 26, 0.59),
        ] {
            page.regions.push(
                serde_json::from_value(serde_json::json!({
                    "kind":kind,"text":text,"confidence":score,
                    "rect":{"x":x as f32/640.,"y":y as f32/360.,"w":w as f32/640.,"h":h as f32/360.}
                }))
                .unwrap(),
            );
        }
        let mut source = RgbImage::from_pixel(640, 360, Rgb([192; 3]));
        for y in 130..175 {
            for x in 338..417 {
                source.put_pixel(x, y, Rgb([128; 3]));
            }
        }
        for y in 0_u32..27 {
            for x in 0_u32..24 {
                if x.abs_diff(12_u32).abs_diff(y / 3) <= 2
                    || (15..18).contains(&y) && (6..19).contains(&x)
                {
                    source.put_pixel(345 + x, 140 + y, Rgb([221; 3]));
                }
                if x < 4
                    || y < 4
                    || (11..15).contains(&y)
                    || (x >= 20 && y < 14)
                    || (y > 14 && x.abs_diff(y - 4) < 3)
                {
                    source.put_pixel(385 + x, 140 + y, Rgb([221; 3]));
                }
            }
            for x in 0..28 {
                if !(4..24).contains(&x) || !(4..23).contains(&y) {
                    source.put_pixel(344 + x, 187 + y, Rgb([0; 3]));
                }
            }
        }
        let cells = CommandCells::capture(&source, &page);
        assert_eq!(cells.cells.len(), 3);
        let mut output = source.clone();
        cells.apply(&mut output);
        for y in 130..224 {
            for x in 338..417 {
                let original = source.get_pixel(x, y).0;
                let wanted = match original[0] {
                    128 => [192; 3],
                    221 => [0; 3],
                    _ => original,
                };
                assert_eq!(output.get_pixel(x, y).0, wanted, "({x},{y})");
            }
        }
        normalize_mode_labels(&mut page.regions, &source);
        assert_eq!(page.regions[2].kind, Kind::Label);
        for (x, y) in [(358, 201), (390, 201)] {
            let mut invalid = source.clone();
            invalid.put_pixel(x, y, Rgb([0; 3]));
            assert!(ar_blocks(&invalid, &page).is_empty());
        }
        page.regions[2].kind = Kind::Protect;
        assert!(ar_blocks(&source, &page).is_empty());
    }

    #[test]
    fn command_trio_keeps_both_u_stems_and_leaves_the_fourth_position_empty() {
        for offset in [10, 14] {
            let mut page = Page::new(
                0,
                "trio".into(),
                crate::model::Source::Image("unused".into()),
            );
            for (kind, text, x, y, w, h) in [
                ("Tag", "PBE-1200A", 145, 50, 216, 38),
                ("Value", "0", 334, 195, 39, 35),
            ] {
                page.regions.push(serde_json::from_value(serde_json::json!({
                    "kind":kind,"text":text,"confidence":0.99,
                    "rect":{"x":x as f32/640.,"y":y as f32/360.,"w":w as f32/640.,"h":h as f32/360.}
                })).unwrap());
            }
            let mut image = RgbImage::from_pixel(640, 360, Rgb([192; 3]));
            for y in 0..50 {
                for x in 0..40 {
                    let row = (offset..offset + 29).contains(&y);
                    let p = if row && (26..33).contains(&x) {
                        [255, 199, 199]
                    } else if row
                        && ((7..12).contains(&x) || (7..30).contains(&x) && y >= offset + 24)
                    {
                        [255; 3]
                    } else {
                        [255, 0, 0]
                    };
                    image.put_pixel(338 + x, 130 + y, Rgb(p));
                    let q = if row
                        && ((7..12).contains(&x) || (7..30).contains(&x) && y < offset + 5)
                    {
                        221
                    } else {
                        128
                    };
                    image.put_pixel(381 + x, 130 + y, Rgb([q; 3]));
                    if (10..40).contains(&y)
                        && (7..37).contains(&x)
                        && (!(11..31).contains(&x) || !(15..35).contains(&y))
                    {
                        image.put_pixel(338 + x, 185 + y, Rgb([0; 3]));
                    }
                }
            }
            let mut missing = image.clone();
            missing.put_pixel(358, 210, Rgb([0; 3]));
            assert!(ModeBlock::trio(&missing, 338, 130, 40, 50).is_none());
            // The companion can sit left of U and be one column narrower.
            let mut mirrored = image.clone();
            for y in 130..180 {
                for i in 0..40 {
                    if i < 39 {
                        mirrored.put_pixel(299 + i, y, *image.get_pixel(381 + i, y));
                    }
                    mirrored.put_pixel(381 + i, y, Rgb([192; 3]));
                }
            }
            let trio = ModeBlock::trio(&mirrored, 338, 130, 40, 50).unwrap();
            assert!(trio.mirror_x);
            let cells = CommandCells::capture(&mirrored, &page);
            assert_eq!(cells.cells.len(), 3);
            cells.apply(&mut mirrored);
            assert_eq!(mirrored.get_pixel(298, 150).0, [192; 3]);
            assert_eq!(mirrored.get_pixel(307, 150).0, [0; 3]);
            assert_eq!(mirrored.get_pixel(335, 150).0, [192; 3]);
            for y in 185..235 {
                for x in 298..421 {
                    assert_eq!(mirrored.get_pixel(x, y), image.get_pixel(x, y));
                }
            }
            normalize_mode_labels(&mut page.regions, &image);
            assert_eq!(page.regions[1].kind, Kind::Label);
            let cells = CommandCells::capture(&image, &page);
            assert_eq!(cells.cells.len(), 3);
            cells.apply(&mut image);
            assert_eq!(image.get_pixel(347, 151).0, [0; 3]);
            assert_eq!(image.get_pixel(357, 151).0, [192; 3]);
            assert_eq!(image.get_pixel(367, 151).0, [42; 3]);
            for (x, y) in [(338, 130), (381, 130), (338, 185)] {
                assert_eq!(image.get_pixel(x + 2, y + 15).0, [192; 3]);
                assert_eq!(image.get_pixel(x + 37, y + 15).0, [192; 3]);
            }
            for y in 185..235 {
                for x in 381..421 {
                    assert_eq!(image.get_pixel(x, y).0, [192; 3]);
                }
            }
        }
    }

    #[test]
    fn mirrored_commands_keep_the_same_four_glyphs_without_letter_ocr() {
        let mut page = Page::new(
            0,
            "pump".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions.push(
            serde_json::from_value(serde_json::json!({
                "kind":"Tag", "text":"PBA-1800D", "confidence":0.99,
                "rect":{"x":0.36,"y":0.14,"w":0.24,"h":0.1}
            }))
            .unwrap(),
        );
        let mut previous = Vec::new();
        for (height, pitch, offsets) in [(44, 50, [11, 9]), (45, 47, [9, 12])] {
            let mut image = RgbImage::from_pixel(620, 370, Rgb([192; 3]));
            let block = ModeBlock {
                x: 286,
                y: 130,
                width: 39,
                height,
                pitch_x: 43,
                pitch_y: pitch,
                count: 4,
                cols: 2,
                mirror_x: false,
            };
            for (i, (x, y)) in block.cells().enumerate() {
                let base = [[255, 0, 0], [128; 3], [192; 3], [255, 0, 0]][i];
                for j in 0..height {
                    for k in 0..39 {
                        image.put_pixel(x + k, y + j, Rgb(base));
                    }
                }
                for j in 0..27 {
                    for k in 0..26 {
                        let ink = match i {
                            0 if k >= 20 => [255, 199, 199],
                            0 if k < 5 || j >= 22 => [255; 3],
                            1 if k < 5 || j >= 22 => [221; 3],
                            2 if !(4..22).contains(&k) || !(4..23).contains(&j) => [0; 3],
                            3 if (10..16).contains(&k) || j < 4 => [255; 3],
                            _ => continue,
                        };
                        image.put_pixel(x + 7 + k, y + offsets[i / 2] + j, Rgb(ink));
                    }
                }
            }
            assert!(block.source_grid(&image));
            // Unequal rasterized heights must leave neither a red fringe
            // nor a visual difference between two equivalent command grids.
            if height == 44 {
                let (x, y) = (block.x + block.pitch_x, block.y + pitch + height);
                for i in x..x + block.width {
                    image.put_pixel(i, y, Rgb([255, 0, 0]));
                }
                assert_eq!(block.complete_red_row(&image).height, 45);
                let mut crossing = image.clone();
                crossing.put_pixel(x + 1, y + 1, Rgb([95; 3]));
                assert_eq!(block.complete_red_row(&crossing).height, 44);
            }
            let cells = CommandCells::capture(&image, &page);
            assert_eq!(cells.cells.len(), 4);
            cells.apply(&mut image);
            assert!(image.pixels().all(|p| px_sat(p.0) == 0));
            let mut current = Vec::new();
            for (x, y) in block.cells() {
                let cell = imageops::crop_imm(&image, x + 2, y + 5, 35, 35).to_image();
                for i in 0..35 {
                    assert_eq!(cell.get_pixel(i, 1).0, [0; 3]);
                    assert_eq!(cell.get_pixel(i, 33).0, [0; 3]);
                }
                current.push(cell);
            }
            let u = &current[0];
            assert_eq!(u.get_pixel(5, 12).0, [0; 3]);
            assert_eq!(u.get_pixel(16, 12).0, [221; 3]);
            assert_eq!(u.get_pixel(25, 12).0, [49; 3]);
            assert_eq!(u.get_pixel(16, 30).0, [0; 3]);
            assert_eq!(u.get_pixel(16, 31).0, [221; 3]);
            if !previous.is_empty() {
                assert_eq!(current, previous);
            }
            previous = current;
            assert!(!block.source_grid(&image));
        }
    }
}

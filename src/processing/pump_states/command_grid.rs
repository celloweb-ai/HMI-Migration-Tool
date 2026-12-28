use super::*;

impl ModeBlock {
    /// A PDF rasterizer may round the second row of red commands one pixel
    /// taller. Include that row before overlap and protection checks, only
    /// when it belongs to the tile and the other three margins are blank.
    pub(super) fn complete_red_row(self, image: &RgbImage) -> Self {
        if self.pitch_y <= self.height || self.y + self.pitch_y + self.height + 1 >= image.height()
        {
            return self;
        }
        let red = [255, 0, 0];
        let mut extended = false;
        for (x, y) in self.cells() {
            let bottom = y + self.height;
            let row = |j, color| (x..x + self.width).all(|i| image.get_pixel(i, j).0 == color);
            if row(bottom, [192; 3]) {
                continue;
            }
            if extended
                || !row(bottom, red)
                || !row(bottom - 1, red)
                || !row(bottom + 1, [192; 3])
                || !row(y, red)
            {
                return self;
            }
            extended = true;
        }
        if extended && self.source_grid(image) {
            Self {
                height: self.height + 1,
                ..self
            }
        } else {
            self
        }
    }

    /// Three commands have one red tile, its gray companion and an
    /// unboxed O below. Do not add a fourth tile on the empty canvas.
    pub(super) fn trio(image: &RgbImage, x: u32, y: u32, width: u32, height: u32) -> Option<Self> {
        let pitch_y = height + height / 10;
        if width.min(height) < 14
            || x + 2 * width + width / 3 > image.width()
            || y + pitch_y + height > image.height()
            || image.get_pixel(x + 1, y + 1).0 != [255, 0, 0]
        {
            return None;
        }
        let pitch_x =
            (width..=width + width / 3).find(|&k| image.get_pixel(x + k, y + 1).0 == [128; 3])?;
        let block = Self {
            x,
            y,
            width,
            height,
            pitch_x,
            pitch_y,
            count: 3,
            cols: 2,
        };
        if !block.source_grid(image) {
            return None;
        }
        block.lower_loop(image).then_some(block)
    }

    /// The inactive A/R pair sits above an unboxed O on some pump layouts.
    /// Only these two neutral, light-on-gray cells with an isolated loop and
    /// a blank fourth position share the O's unframed presentation.
    pub(super) fn ar_over_o(self, image: &RgbImage) -> Option<Self> {
        let (w, h) = (self.width, self.height);
        if self.count != 2 || self.cols != 2 || w.min(h) < 14 {
            return None;
        }
        let block = Self {
            pitch_y: h + h / 10,
            count: 3,
            ..self
        };
        if block.x + block.pitch_x + w > image.width()
            || block.y + block.pitch_y + h > image.height()
            || !block.lower_loop(image)
        {
            return None;
        }
        let (x, y) = (block.x, block.y + block.pitch_y);
        if !(y..y + h).all(|j| {
            (x..x + w).all(|i| {
                let p = image.get_pixel(i, j).0;
                let edge = i == x || i + 1 == x + w || j == y || j + 1 == y + h;
                p == [192; 3] || (!edge && px_sat(p) == 0 && p[0] < 192)
            })
        }) {
            return None;
        }
        for (x, y) in self.cells() {
            if !(y..y + h).all(|j| {
                (x..x + w).all(|i| {
                    let p = image.get_pixel(i, j).0;
                    let edge = i == x || i + 1 == x + w || j == y || j + 1 == y + h;
                    p == [128; 3] || (!edge && px_sat(p) == 0 && p[0] > 128)
                })
            }) {
                return None;
            }
        }
        Some(block)
    }

    fn lower_loop(self, image: &RgbImage) -> bool {
        let Self {
            x,
            y,
            width,
            height,
            pitch_x,
            pitch_y,
            ..
        } = self;
        let canvas = |a, b| image.get_pixel(a, b).0 == [192; 3];
        if !(y + pitch_y..y + pitch_y + height)
            .all(|b| (x + pitch_x..x + pitch_x + width).all(|a| canvas(a, b)))
        {
            return false;
        }
        // The lower command is an isolated loop with an open centre.
        let (cx, cy) = (x + width / 2, y + pitch_y + height / 2);
        let dark = |a, b| image.get_pixel(a, b)[0] < 110;
        canvas(cx, cy)
            && (x..cx).any(|a| dark(a, cy))
            && (cx..x + width).any(|a| dark(a, cy))
            && (y + pitch_y..cy).any(|b| dark(cx, b))
            && (cy..y + pitch_y + height).any(|b| dark(cx, b))
    }

    /// A mirrored pump command grid can lose all four OCR labels. Require
    /// two diagonal red cells, a dark companion above, the canvas below,
    /// and four compact glyphs on their own original surfaces.
    pub(super) fn source_grid(self, image: &RgbImage) -> bool {
        let (w, h) = (self.width, self.height);
        if !matches!(self.count, 3 | 4)
            || self.cols != 2
            || w.min(h) < 14
            || !(w..=w + w / 3).contains(&self.pitch_x)
            || !(h..=h + h / 3).contains(&self.pitch_y)
        {
            return false;
        }
        let red = [255, 0, 0];
        let surfaces = if image.get_pixel(self.x + 1, self.y + 1).0 == red {
            [red, [128; 3], [192; 3], red]
        } else {
            [[128; 3], red, red, [192; 3]]
        };
        for ((left, top), base) in self.cells().zip(surfaces) {
            let (mut l, mut t, mut r, mut b) = (w, h, 0, 0);
            for y in 1..h - 1 {
                for x in 1..w - 1 {
                    let p = image.get_pixel(left + x, top + y).0;
                    if p == base {
                        continue;
                    }
                    if p[1] != p[2]
                        || p[0] != if base == red { 255 } else { p[1] }
                        || (if base == [192; 3] {
                            p[1] >= 192
                        } else {
                            p[1] <= base[1]
                        })
                    {
                        return false;
                    }
                    l = l.min(x);
                    t = t.min(y);
                    r = r.max(x + 1);
                    b = b.max(y + 1);
                }
            }
            if l < w / 10
                || t < h / 10
                || r > w - w / 10
                || b > h - h / 10
                || r.saturating_sub(l) < w / 3
                || b.saturating_sub(t) < h / 2
            {
                return false;
            }
        }
        true
    }
}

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
                        && (6..36).contains(&x)
                        && (!(11..31).contains(&x) || !(15..35).contains(&y))
                    {
                        image.put_pixel(338 + x, 185 + y, Rgb([0; 3]));
                    }
                }
            }
            let mut missing = image.clone();
            missing.put_pixel(358, 210, Rgb([0; 3]));
            assert!(ModeBlock::trio(&missing, 338, 130, 40, 50).is_none());
            normalize_mode_labels(&mut page.regions, &image);
            assert_eq!(page.regions[1].kind, Kind::Label);
            let cells = CommandCells::capture(&image, &page);
            assert_eq!(cells.cells.len(), 3);
            cells.apply(&mut image);
            assert_eq!(image.get_pixel(347, 151).0, [0; 3]);
            assert_eq!(image.get_pixel(357, 151).0, [221; 3]);
            assert_eq!(image.get_pixel(367, 151).0, [49; 3]);
            for (x, y) in [(338, 130), (381, 130), (338, 185)] {
                assert_eq!(image.get_pixel(x + 2, y + 15).0, [0; 3]);
                assert_eq!(image.get_pixel(x + 37, y + 15).0, [0; 3]);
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

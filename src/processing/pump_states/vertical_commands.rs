//! Fans can carry a single U or A. Standby equipment may have an L above it.
//! These tests prove the existing strokes only. No letters are synthesized.
use super::*;

impl ModeBlock {
    pub(super) fn standby_letters(self, img: &RgbImage, page: &Page) -> bool {
        let (w, h) = (self.width, self.height);
        let (x, top, bottom) = (self.x, self.y, self.y + self.pitch_y);
        if self.cols != 1
            || self.count != 2
            || w.min(h) < 14
            || x + w > img.width()
            || bottom + h > img.height()
            || !page.regions.iter().any(|r| {
                r.kind == Kind::Status
                    && !r.manual
                    && r.remove
                    && matches!(r.text.trim(), "SBY" | "DTY")
                    && r.confidence.unwrap_or_default() >= 0.95
                    && r.rect.clipped_local(page.crop).is_some_and(|q| {
                        let (l, t, right, b) = q.to_pixel_rect(img.width(), img.height());
                        (t + b).abs_diff(2 * bottom + h) <= h / 2
                            && (right.abs_diff(x) <= w || l.abs_diff(x + w) <= w)
                            && right - l >= w * 3 / 2
                            && (b - t).abs_diff(h) <= h / 3
                    })
            })
        {
            return false;
        }
        let gray = [128; 3];
        let red = [255, 0, 0];
        let lower = img.get_pixel(x, bottom).0;
        if lower != red && lower != gray {
            return false;
        }
        for (y, base) in [(top, gray), (bottom, lower)] {
            for j in 0..h {
                for i in 0..w {
                    let p = img.get_pixel(x + i, y + j).0;
                    if p == base {
                        continue;
                    }
                    if i == 0
                        || i + 1 == w
                        || j == 0
                        || j + 1 == h
                        || p[1] != p[2]
                        || p[1] <= base[1]
                        || p[0] != if base == red { 255 } else { p[1] }
                    {
                        return false;
                    }
                }
            }
        }
        let ink = |i, j| img.get_pixel(x + i, top + j)[1] > 180;
        let stem = |i| (h / 5..h * 4 / 5).filter(|&j| ink(i, j)).count() * 5 >= h as usize * 2;
        let foot = |j| (w / 4..w * 4 / 5).filter(|&i| ink(i, j)).count() * 3 >= w as usize;
        if !(w / 6..w / 2).any(stem)
            || !(h * 2 / 3..h * 9 / 10).any(foot)
            || (h / 5..h * 3 / 5).any(|j| (w / 2..w).any(|i| ink(i, j)))
        {
            return false;
        }
        if lower == red {
            self.u_strokes(img, bottom)
        } else {
            self.a_strokes(img, bottom)
        }
    }

    // Two upright stems, an open centre and a low connecting stroke
    // distinguish U from the two diagonal arms of an actual V.
    fn u_strokes(self, img: &RgbImage, top: u32) -> bool {
        let (w, h) = (self.width, self.height);
        let stroke = |i, j| img.get_pixel(self.x + i, top + j)[1] > 170;
        let vertical = |i| (h / 4..h * 3 / 4).filter(|&j| stroke(i, j)).count() * 3 >= h as usize;
        (w / 8..w * 2 / 5).any(vertical)
            && (w * 3 / 5..w * 7 / 8).any(vertical)
            && (h / 4..h * 2 / 3).all(|j| !stroke(w / 2, j))
            && (h * 2 / 3..h * 9 / 10).any(|j| (w / 3..w * 2 / 3).all(|i| stroke(i, j)))
    }

    pub(super) fn isolated_u(self, img: &RgbImage) -> bool {
        let (w, h) = (self.width, self.height);
        self.count == 1
            && self.pitch_y == 0
            && w.min(h) >= 14
            && self.u_strokes(img, self.y)
            && (0..h).all(|j| {
                (0..w).all(|i| {
                    let p = img.get_pixel(self.x + i, self.y + j).0;
                    p == [255, 0, 0]
                        || (i > 0 && i + 1 < w && j > 0 && j + 1 < h && p[0] == 255 && p[1] == p[2])
                })
            })
    }

    /// Only after proving an isolated A or U. Weak shadows must fit inside
    /// the A tile. Never treat a nearby reading or operator choice as ink.
    pub(super) fn command_ocr(
        self,
        r: &crate::model::Region,
        page: &Page,
        img: &RgbImage,
        active: bool,
        left: bool,
    ) -> bool {
        if r.manual
            || r.remove
            || r.removal_requested
            || r.review_choice.is_some()
            || crate::safety::is_safety(r)
        {
            return false;
        }
        let Some(q) = r.rect.clipped_local(page.crop) else {
            return false;
        };
        let (l, t, right, b) = q.to_pixel_rect(img.width(), img.height());
        if active {
            r.kind == Kind::Label
                && r.text.trim().eq_ignore_ascii_case("U")
                && l.abs_diff(self.x) <= self.width / 5
                && right.abs_diff(self.x + self.width) <= self.width / 5
                && t.abs_diff(self.y) <= self.height / 5
                && b.abs_diff(self.y + self.height) <= self.height / 5
        } else {
            let weak = if left {
                r.kind == Kind::Label && r.text.trim() == "T" && r.confidence.unwrap_or(1.) < 0.35
            } else {
                r.kind == Kind::Value && r.text.trim() == "4" && r.confidence.unwrap_or(1.) < 0.25
            };
            weak && !r.independently_confirmed
                && l >= self.x
                && t >= self.y
                && right <= self.x + self.width
                && b <= self.y + self.height
                && right - l >= self.width / 3
                && b - t >= self.height / 2
                && (l + right).abs_diff(self.x * 2 + self.width) <= self.width / 2
        }
    }

    // Inactive A has a narrow apex, crossbar and separated feet.
    fn a_strokes(self, img: &RgbImage, top: u32) -> bool {
        let (w, h) = (self.width, self.height);
        let stroke = |i, j| img.get_pixel(self.x + i, top + j)[1] > 170;
        (h / 5..h * 2 / 5).any(|j| (w * 2 / 5..w * 3 / 5).any(|i| stroke(i, j)))
            && (h / 2..h * 3 / 4).any(|j| (w / 3..w * 2 / 3).all(|i| stroke(i, j)))
            && (h * 3 / 4..h * 9 / 10).any(|j| {
                !stroke(w / 2, j)
                    && (w / 10..w / 3).any(|i| stroke(i, j))
                    && (w * 2 / 3..w * 9 / 10).any(|i| stroke(i, j))
            })
    }

    /// A fan's automatic command may have no OCR region. In addition to
    /// the A strokes require a closed gray tile and a hole above the bar.
    pub(super) fn isolated_a(self, img: &RgbImage) -> bool {
        let (w, h) = (self.width, self.height);
        if self.count != 1 || w.min(h) < 14 || !self.a_strokes(img, self.y) {
            return false;
        }
        let pixel = |i, j| img.get_pixel(self.x + i, self.y + j).0;
        (0..h).all(|j| {
            (0..w).all(|i| {
                let p = pixel(i, j);
                p == [128; 3]
                    || (i > 0 && i + 1 < w && j > 0 && j + 1 < h && px_sat(p) == 0 && p[0] > 128)
            })
        }) && (h * 2 / 5..h * 3 / 5).any(|j| {
            (w / 3..w * 2 / 3).any(|i| {
                pixel(i, j)[0] < 170
                    && (w / 5..i).any(|x| pixel(x, j)[0] > 170)
                    && (i + 1..w * 4 / 5).any(|x| pixel(x, j)[0] > 170)
            })
        })
    }

    /// Only a weak, automatic OCR shadow centred on the proven lower U
    /// may yield. A confirmed voltage reading or operator choice still wins.
    pub(super) fn weak_voltage_shadow(
        self,
        r: &crate::model::Region,
        page: &Page,
        w: u32,
        h: u32,
    ) -> bool {
        if r.kind != Kind::Unit
            || r.text.trim() != "V"
            || r.manual
            || r.remove
            || r.independently_confirmed
            || r.confidence.unwrap_or(1.) >= 0.5
        {
            return false;
        }
        let Some(rect) = r.rect.clipped_local(page.crop) else {
            return false;
        };
        let (l, t, right, b) = rect.to_pixel_rect(w, h);
        let (x, y) = (self.x, self.y + self.pitch_y);
        l.abs_diff(x) <= self.width / 6
            && right.abs_diff(x + self.width) <= self.width / 6
            && t.abs_diff(y) <= self.height / 4
            && b.abs_diff(y + self.height) <= self.height / 4
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Region, ReviewChoice, Source};

    fn isolated_example(tag: &str, width: u32, with_ocr: bool) -> (RgbImage, Page) {
        let mut img = RgbImage::from_pixel(512, 320, Rgb([192; 3]));
        let mut page = Page::new(0, "fan".into(), Source::Image("unused".into()));
        let region = |kind: &str, text: &str, x: u32, y: u32, w: u32, h: u32| -> Region {
            serde_json::from_value(serde_json::json!({
                "kind":kind, "text":text, "confidence":0.99, "remove":false,
                "rect":{"x":x as f32/512.,"y":y as f32/320.,"w":w as f32/512.,"h":h as f32/320.}
            }))
            .unwrap()
        };
        page.regions.push(region("Tag", tag, 44, 28, 205, 38));
        if with_ocr {
            page.regions
                .push(region("Unit", "A", 241, 163, width - 2, 44));
        }
        for j in 0u32..49 {
            img.put_pixel(224, 160 + j, Rgb([0; 3]));
            for i in 0..width {
                let ink = (13..43).contains(&j) && i.abs_diff(19).abs_diff((j - 13) * 2 / 5) <= 2
                    || (30..33).contains(&j) && (12..27).contains(&i);
                img.put_pixel(240 + i, 160 + j, Rgb([if ink { 221 } else { 128 }; 3]));
            }
        }
        (img, page)
    }

    #[test]
    fn fan_and_pump_keep_the_entire_a_separate_from_the_lower_rim() {
        for (tag, width, ocr) in [
            ("ZAL-1234A", 40, false),
            ("ZAL-1234B", 39, false),
            ("ZAL-1234B", 39, true),
            ("FM-1234A", 39, true),
            ("PBE-1234A", 40, true),
        ] {
            let (src, page) = isolated_example(tag, width, ocr);
            let cells = CommandCells::capture(&src, &page);
            assert_eq!(cells.cells.len(), 1, "{tag}");
            let mut out = src.clone();
            cells.apply(&mut out);
            let frame = symbol_catalog::Command::fit(width, 49).unwrap();
            for (x, y, pixel) in out.enumerate_pixels() {
                if !(240..240 + width).contains(&x) || !(160..209).contains(&y) {
                    assert_eq!(pixel, src.get_pixel(x, y));
                    continue;
                }
                let (i, j) = (x - 240, y - 160);
                let rim = (frame.left..frame.left + frame.side).contains(&i)
                    && (frame.top..frame.top + frame.side).contains(&j)
                    && (i < frame.left + frame.stroke
                        || i + frame.stroke >= frame.left + frame.side
                        || j < frame.top + frame.stroke
                        || j + frame.stroke >= frame.top + frame.side);
                // The source A spans rows 13..43. Centering the 30-row
                // glyph moves it up four rows without resampling its ink.
                let ink = j < 45 && src.get_pixel(x, y + 4)[0] == 221;
                assert_eq!(
                    pixel.0,
                    [if rim || ink { 0 } else { 221 }; 3],
                    "{tag} {i},{j}"
                );
            }
        }
    }

    #[test]
    fn fan_u_and_a_keep_their_ink_despite_weak_ocr_and_respect_explicit_choices() {
        for (tag, text, kind, score) in [
            ("HEH-1234A", "u", Kind::Label, 0.85),
            ("HEH-1234B", "4", Kind::Value, 0.15),
            ("CBE-1234B", "T", Kind::Label, 0.28),
            ("CM-1234A", "A", Kind::Unit, 0.99),
        ] {
            let (mut src, mut page) = isolated_example(tag, 39, true);
            if tag.starts_with("CBE-") || tag.starts_with("CM-") {
                page.regions[0].rect.x = 245. / 512.;
            }
            let r = &mut page.regions[1];
            r.kind = kind;
            r.text = text.into();
            r.confidence = Some(score);
            if text == "u" {
                for j in 0..49 {
                    for i in 0..39 {
                        let stroke = (14..40).contains(&j)
                            && ((8..12).contains(&i) || (26..30).contains(&i))
                            || (38..43).contains(&j) && (10..28).contains(&i);
                        src.put_pixel(
                            240 + i,
                            160 + j,
                            Rgb(if stroke { [255; 3] } else { [255, 0, 0] }),
                        );
                    }
                }
            } else {
                r.rect = BoxN {
                    x: 246. / 512.,
                    y: 169. / 320.,
                    w: 21. / 512.,
                    h: 30. / 320.,
                };
            }
            let cells = CommandCells::capture(&src, &page);
            assert_eq!(cells.cells.len(), 1, "{tag}");
            let mut out = src.clone();
            cells.apply(&mut out);
            let ink = imageops::crop_imm(&src, 240, 160, 39, 49)
                .to_image()
                .pixels()
                .filter(|p| p[1] > 180)
                .count();
            let core = imageops::crop_imm(&out, 243, 168, 33, 33).to_image();
            assert_eq!(core.pixels().filter(|p| p[0] == 0).count(), ink, "{tag}");
            assert!(core
                .pixels()
                .all(|p| matches!(p.0, [0, 0, 0] | [221, 221, 221])));
            assert_eq!(out.get_pixel(242, 180).0, [0; 3]);
            assert_eq!(out.get_pixel(224, 180), src.get_pixel(224, 180));
            let mut render = page.clone();
            cells.assign_render_roles(&mut render);
            assert_eq!(render.regions[1].kind, Kind::Label);
            assert_eq!(page.regions[1].kind, kind);
            if kind == Kind::Value {
                let mut confirmed = page.clone();
                confirmed.regions[1].independently_confirmed = true;
                assert!(CommandCells::capture(&src, &confirmed).cells.is_empty());
                confirmed.regions[1].independently_confirmed = false;
                confirmed.regions[1].confidence = Some(0.98);
                assert!(CommandCells::capture(&src, &confirmed).cells.is_empty());
            }
            page.regions[1].choose(ReviewChoice::Keep);
            assert!(CommandCells::capture(&src, &page).cells.is_empty(), "{tag}");
        }
    }

    #[test]
    fn fan_requires_an_a_and_excludes_current_readings_and_protected_cells() {
        let (src, page) = isolated_example("ZAL-1234A", 40, false);
        let mut no_bar = src.clone();
        for j in 190..193 {
            for i in 254..266 {
                no_bar.put_pixel(i, j, Rgb([128; 3]));
            }
        }
        assert!(CommandCells::capture(&no_bar, &page).cells.is_empty());
        let mut no_tag = page.clone();
        no_tag.regions.clear();
        assert!(CommandCells::capture(&src, &no_tag).cells.is_empty());
        for (kind, text, x) in [("Protect", "", 240), ("Value", "5.00", 180)] {
            let mut guarded = page.clone();
            guarded.regions.push(
                serde_json::from_value(serde_json::json!({
                    "kind":kind, "text":text, "confidence":0.99,
                    "rect":{"x":x as f32/512., "y":165./320., "w":40./512., "h":38./320.}
                }))
                .unwrap(),
            );
            assert!(CommandCells::capture(&src, &guarded).cells.is_empty());
        }
    }

    fn example(blower: bool, active: bool) -> (RgbImage, Page, u32) {
        let mut source = RgbImage::from_pixel(512, 320, Rgb([192; 3]));
        let mut page = Page::new(0, "commands".into(), Source::Image("unused".into()));
        let x = if blower { 150 } else { 260 };
        let sby = if blower { 40 } else { 314 };
        let tag = if blower { 200 } else { 100 };
        let region = |kind, text: &str, l: u32, t: u32, width: u32, height: u32| Region {
            uid: crate::model::new_region_id(),
            rect: BoxN {
                x: l as f32 / 512.,
                y: t as f32 / 320.,
                w: width as f32 / 512.,
                h: height as f32 / 320.,
            },
            kind,
            text: text.into(),
            manual: false,
            remove: kind == Kind::Status,
            numeric_only: false,
            number_bbox: None,
            independently_confirmed: false,
            confidence: Some(0.99),
            review_choice: None,
            removal_requested: false,
        };
        page.regions.push(region(
            Kind::Tag,
            if blower { "CBE-1234A" } else { "PBE-1234B" },
            tag,
            36,
            150,
            32,
        ));
        page.regions
            .push(region(Kind::Status, "SBY", sby, 154, 96, 48));
        if !blower {
            let mut unit = region(Kind::Unit, "V", x + 2, 159, 39, 39);
            unit.confidence = Some(0.45);
            unit.review_choice = Some(ReviewChoice::Keep);
            page.regions.push(unit);
        }
        for i in 0..500 {
            source.put_pixel(i, 99, Rgb([95; 3]));
        }
        for j in 0..48 {
            for i in 0..40 {
                let l = (11..15).contains(&i) && (9..38).contains(&j)
                    || (11..30).contains(&i) && (34..38).contains(&j);
                source.put_pixel(x + i, 100 + j, Rgb([if l { 221 } else { 128 }; 3]));
                let u = ((9..13).contains(&i) || (27..31).contains(&i)) && (10..37).contains(&j)
                    || (11..29).contains(&i) && (36..40).contains(&j);
                let a = (10..40).contains(&j) && i.abs_diff(20).abs_diff((j - 10) * 2 / 5) <= 2
                    || (11..30).contains(&i) && (29..33).contains(&j);
                let pixel = match (active, u, a) {
                    (true, true, _) => [255; 3],
                    (true, false, _) => [255, 0, 0],
                    (false, _, true) => [221; 3],
                    _ => [128; 3],
                };
                source.put_pixel(x + i, 154 + j, Rgb(pixel));
            }
        }
        (source, page, x)
    }

    #[test]
    fn duty_pump_with_only_an_ocr_a_keeps_the_unclaimed_l_above_it() {
        let (src, mut page, x) = example(false, false);
        page.regions[1].text = "DTY".into();
        page.regions[2].text = "A".into();
        page.regions[2].confidence = Some(0.99);
        let cells = CommandCells::capture(&src, &page);
        assert_eq!(cells.cells.len(), 2);
        let mut out = src.clone();
        cells.apply(&mut out);
        assert_eq!(out.get_pixel(x + 2, 120).0, [0; 3]);
        assert_eq!(out.get_pixel(x + 2, 174).0, [0; 3]);
        assert_eq!(out.get_pixel(x, 99), src.get_pixel(x, 99));
        let mut guard = page.regions[2].clone();
        guard.uid = crate::model::new_region_id();
        guard.kind = Kind::Protect;
        guard.manual = true;
        guard.rect.y = 101. / 320.;
        page.regions.push(guard);
        let mut restored = src.clone();
        CommandCells::capture(&src, &page).apply(&mut restored);
        assert_eq!(restored.get_pixel(x + 2, 120), src.get_pixel(x + 2, 120));
    }

    #[test]
    fn standby_commands_keep_real_l_u_and_a_inside_their_own_frames() {
        for (blower, active) in [(false, true), (true, true), (true, false)] {
            let (src, mut page, x) = example(blower, active);
            let cells = CommandCells::capture(&src, &page);
            assert_eq!(cells.cells.len(), 2);
            if !blower {
                cells.assign_render_roles(&mut page);
                assert_eq!(page.regions[2].kind, Kind::Label);
            }
            // Model or alarm cleanup has removed both cells and surroundings.
            // Restore only the original command coverage, never the SBY badge.
            let mut out = RgbImage::from_pixel(512, 320, Rgb([192; 3]));
            for i in 0..500 {
                out.put_pixel(i, 99, Rgb([95; 3]));
            }
            let before = out.clone();
            cells.apply(&mut out);
            for (i, j, p) in out.enumerate_pixels() {
                if !(x..x + 40).contains(&i)
                    || !((100..148).contains(&j) || (154..202).contains(&j))
                {
                    assert_eq!(p, before.get_pixel(i, j));
                }
            }
            for top in [100, 154] {
                let patch = imageops::crop_imm(&out, x, top, 40, 48).to_image();
                let original = imageops::crop_imm(&src, x, top, 40, 48).to_image();
                let ink = original.pixels().filter(|p| p[1] > 180).count();
                let core = imageops::crop_imm(&patch, 4, 8, 32, 32).to_image();
                assert!(ink > 100);
                assert_eq!(core.pixels().filter(|p| p[0] == 0).count(), ink);
                assert!(patch
                    .pixels()
                    .all(|p| matches!(p.0, [0, 0, 0] | [221, 221, 221])));
                for i in 2..38 {
                    for (a, b) in [(i, 6), (i, 41), (2, i + 4), (37, i + 4)] {
                        assert_eq!(patch.get_pixel(a, b).0, [0; 3]);
                    }
                }
            }
        }
    }

    #[test]
    fn standby_inventory_requires_the_source_u_and_retains_operator_decisions() {
        let (img, mut page, _) = example(false, true);
        let mut untouched = page.regions.clone();
        correct_standby_units(&img, &mut untouched);
        assert_eq!(untouched[2].text, "V");
        page.regions[2].review_choice = None;
        let mut bare = page.regions.clone();
        bare.remove(1);
        correct_standby_units(&img, &mut bare);
        assert_eq!(bare[1].kind, Kind::Unit);
        correct_standby_units(&img, &mut page.regions);
        assert_eq!(page.regions[2].text, "U");
        assert_eq!(page.regions[2].kind, Kind::Label);
        assert_eq!(CommandCells::capture(&img, &page).cells.len(), 2);
    }

    #[test]
    fn standby_requires_a_real_pair_and_respects_voltage_and_manual_guards() {
        let (mut img, page, x) = example(false, true);
        for keep in 0..4 {
            let mut protected = page.clone();
            let v = &mut protected.regions[2];
            match keep {
                0 => v.independently_confirmed = true,
                1 => v.confidence = Some(0.97),
                2 => v.manual = true,
                _ => v.kind = Kind::Protect,
            }
            assert!(vertical_pair_blocks(&img, &protected).is_empty());
        }
        let mut no_anchor = page.clone();
        no_anchor.regions.remove(1);
        assert!(vertical_pair_blocks(&img, &no_anchor).is_empty());
        for j in 190..194 {
            for i in x + 11..x + 29 {
                img.put_pixel(i, j, Rgb([255, 0, 0]));
            }
        }
        assert!(vertical_pair_blocks(&img, &page).is_empty());
        let (img, mut inactive, _) = example(true, false);
        inactive.regions.remove(1);
        assert!(vertical_pair_blocks(&img, &inactive).is_empty());
    }
}

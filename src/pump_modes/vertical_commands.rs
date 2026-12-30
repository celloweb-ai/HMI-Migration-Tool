//! Fans can carry a single U or A. Standby equipment may have an L above it.
//! These tests prove the existing strokes only. No letters are synthesized.
use super::*;

impl ModeBlock {
    pub(crate) fn standby_letters(self, img: &RgbImage, page: &Page) -> bool {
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

    pub(crate) fn isolated_u(self, img: &RgbImage) -> bool {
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
            || crate::model::seals::is_safety(r)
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
    pub(crate) fn isolated_a(self, img: &RgbImage) -> bool {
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
    pub(crate) fn weak_voltage_shadow(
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

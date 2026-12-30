//! Distinguish an engineering scale from a live level reading. We only
//! recognize an entire printed two-line heading and five decreasing mm
//! elevations in a closed, ruled, neutral table. No OCR edit, decision,
//! pixel replacement or exclusion of a neighbouring readout is allowed.
use super::*;
use crate::model::Region;

pub(super) struct Table {
    left: u32,
    top: u32,
    width: usize,
    // Low byte is source luma. Bit 8 marks a separately proved numeric slot.
    pixels: Vec<u16>,
}

fn elevation(text: &str, name: &str) -> Option<u32> {
    let tail = text.trim().strip_prefix(name)?;
    if !tail.starts_with(char::is_whitespace) {
        return None;
    }
    let digits = tail.trim().strip_suffix("mm")?.trim();
    if digits.is_empty() || digits.len() > 6 || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

impl Table {
    pub(super) fn capture(source: &RgbImage, page: &Page, anchor: &Region) -> Option<Self> {
        elevation(&anchor.text, "NLL")?;
        let (w, h) = source.dimensions();
        let (a, b, c, d) = anchor.rect.clipped_local(page.crop)?.to_pixel_rect(w, h);
        let g = d - b;
        if !(14..=90).contains(&g) || !(3 * g..=9 * g).contains(&(c - a)) {
            return None;
        }
        let (cx, cy) = ((a + c) / 2, (b + d) / 2);
        let black = |x, y| source.get_pixel(x, y).0 == [0; 3];
        // Locate inner edges from the middle row, then include the full
        // stroke on all sides. The centre of the plate has no black glyphs.
        let l = (cx.saturating_sub(8 * g)..cx)
            .rev()
            .find(|&x| black(x, cy))?;
        let r = (cx..w.min(cx + 8 * g)).find(|&x| black(x, cy))?;
        let s = (cy.saturating_sub(5 * g)..cy)
            .rev()
            .find(|&y| black(cx, y))?;
        let bot = (cy..h.min(cy + 5 * g)).find(|&y| black(cx, y))?;
        let top = (s.saturating_sub(5 * g)..s.saturating_sub(g))
            .rev()
            .find(|&y| black(cx, y))?;
        if !(6 * g..=15 * g).contains(&(r - l)) || !(5 * g..=10 * g).contains(&(bot - s)) {
            return None;
        }
        let left = (l.saturating_sub(g / 3)..l)
            .rev()
            .find(|&x| !black(x, cy))?
            + 1;
        let right = (r..w.min(r + g / 3)).find(|&x| !black(x, cy))?;
        let first = (top.saturating_sub(g / 3)..top)
            .rev()
            .find(|&y| !black(cx, y))?
            + 1;
        let sep = (s.saturating_sub(g / 3)..s)
            .rev()
            .find(|&y| !black(cx, y))?
            + 1;
        let bottom = (bot..h.min(bot + g / 3)).find(|&y| !black(cx, y))?;
        let area = ((right - left) * (bottom - first)) as usize;
        if area > 262_144 {
            return None;
        }
        let mut rows = Vec::with_capacity(7);
        for region in &page.regions {
            let Some(rect) = region.rect.clipped_local(page.crop) else {
                continue;
            };
            let (x, y, end, below) = rect.to_pixel_rect(w, h);
            if x >= right || end <= left || y >= bottom || below <= first {
                continue;
            }
            if region.kind != Kind::Label
                || region.manual
                || region.remove
                || region.removal_requested
                || region.review_choice.is_some()
                || region.confidence.unwrap_or_default() < 0.95
                || x <= l
                || end >= r
                || y <= top
                || below >= bot
                || rows.len() >= 7
                || (x + end).abs_diff(l + r) > g * 2
                || !(g / 2..=g * 3 / 2).contains(&(below - y))
                || !(x..end)
                    .any(|i| (y..below).any(|j| (110..=165).contains(&source.get_pixel(i, j)[0])))
            {
                return None;
            }
            rows.push((region, y, below));
        }
        rows.sort_unstable_by_key(|row| row.1);
        if rows.len() != 7
            || rows[0].0.text.trim() != "LIQUID LEVELS"
            || !matches!(rows[1].0.text.trim(), "WATER" | "OIL")
            || rows[1].2 > sep
            || rows[2].1 <= s
            || rows[4].0.uid != anchor.uid
            || rows
                .windows(2)
                .any(|p| p[0].2 > p[1].1 || p[1].1 - p[0].1 > 2 * g)
        {
            return None;
        }
        let mut previous = u32::MAX;
        for (row, label) in rows[2..].iter().zip(["HHLL", "HLL", "NLL", "LLL", "LLLL"]) {
            let level = elevation(&row.0.text, label)?;
            if level >= previous {
                return None;
            }
            previous = level;
        }
        let mut pixels = Vec::with_capacity(area);
        // A verified number column can be neutralized. Keep a lossless
        // reference to all remaining pixels, including the two m glyphs.
        let numeric: Vec<_> = rows[2..]
            .iter()
            .filter_map(|(r, _, _)| crate::processing::limits::level_bounds(source, page, r))
            .collect();
        for y in first..bottom {
            for x in left..right {
                let [v, green, blue] = source.get_pixel(x, y).0;
                let rule = x <= l || x >= r || y <= top || y >= bot || (sep..=s).contains(&y);
                if v != green
                    || v != blue
                    || if rule {
                        v != 0
                    } else {
                        !(110..=192).contains(&v)
                    }
                {
                    return None;
                }
                let planned = numeric
                    .iter()
                    .any(|&(a, b, c, d)| a <= x && x < c && b <= y && y < d);
                pixels.push(if planned {
                    u16::from(v) | 0x100
                } else {
                    u16::from(v)
                });
            }
        }
        Some(Self {
            left,
            top: first,
            width: (right - left) as usize,
            pixels,
        })
    }

    pub(super) fn audit(&self, image: &RgbImage) -> (usize, usize) {
        let changed = self
            .pixels
            .iter()
            .enumerate()
            .filter(|&(index, value)| {
                let x = self.left + (index % self.width) as u32;
                let y = self.top + (index / self.width) as u32;
                let actual = image.get_pixel(x, y).0;
                actual != [*value as u8; 3] && !(*value > 255 && actual == [192; 3])
            })
            .count();
        (self.pixels.len(), changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ReviewChoice, Source};
    use crate::processing::validation::Audit;

    fn fixture() -> (RgbImage, Page) {
        let mut img = RgbImage::from_pixel(512, 512, Rgb([192; 3]));
        let mut page = Page::new(0, "static levels".into(), Source::Image("unused".into()));
        for x in 128..=344 {
            for y in [60, 116, 268] {
                img.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        for y in 60..=268 {
            for x in [128, 344] {
                img.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        for (text, y) in [
            ("LIQUID LEVELS", 70),
            ("OIL", 92),
            ("HHLL 1010mm", 124),
            ("HLL 900mm", 152),
            ("NLL 500mm", 180),
            ("LLL 300mm", 208),
            ("LLLL 0mm", 236),
        ] {
            for x in (180..298).step_by(6) {
                for j in y + 2..y + 17 {
                    img.put_pixel(x, j, Rgb([125; 3]));
                }
            }
            page.regions.push(Region {
                uid: crate::model::new_region_id(),
                kind: Kind::Label,
                text: text.into(),
                rect: BoxN {
                    x: 170. / 512.,
                    y: y as f32 / 512.,
                    w: 132. / 512.,
                    h: 20. / 512.,
                },
                number_bbox: None,
                numeric_only: false,
                manual: false,
                remove: false,
                removal_requested: false,
                independently_confirmed: false,
                confidence: Some(0.99),
                review_choice: None,
            });
        }
        (img, page)
    }

    #[test]
    fn printed_limits_require_exact_preservation_including_units_and_borders() {
        let (source, page) = fixture();
        let audit = || Audit::capture(&source, &page, &Settings::default().operational(), 0);
        let intact = audit().finish(&source);
        assert_eq!((intact.labels, intact.damaged_protected), (0, 0));
        assert!(intact.checked_protected >= 217 * 209);
        for (x, y) in [(240, 186), (294, 184), (128, 187), (160, 116), (168, 240)] {
            let mut changed = source.clone();
            changed.put_pixel(x, y, Rgb([191; 3]));
            let report = audit().finish(&changed);
            assert_eq!(report.damaged_protected, 1);
            let mut qa = crate::experion_theme::run_qa_gate(&changed, changed.dimensions(), 0);
            crate::processing::validation::apply(&mut qa, &report);
            assert!(!qa.passed);
        }
    }

    #[test]
    fn ambiguous_tables_and_live_cells_still_report_numeric_ink() {
        let (source, page) = fixture();
        let verify = |image: &RgbImage, edited: &Page| {
            let report =
                Audit::capture(image, edited, &Settings::default().operational(), 0).finish(image);
            assert_eq!(report.labels, 1);
        };
        for text in ["HLL 100mm", "HLL 900cm", "LEVEL", "HLL 1.00mm"] {
            let mut edited = page.clone();
            edited.regions[3].text = text.into();
            verify(&source, &edited);
        }
        for color in [[221; 3], [195, 0, 0], [0; 3]] {
            let mut changed = source.clone();
            changed.put_pixel(200, 195, Rgb(color));
            verify(&changed, &page);
        }
        let mut changed = source.clone();
        changed.put_pixel(128, 90, Rgb([192; 3]));
        verify(&changed, &page);
        let mut edited = page.clone();
        edited.regions[3].review_choice = Some(ReviewChoice::Pending);
        verify(&source, &edited);
        let mut edited = page.clone();
        edited.regions[3].kind = Kind::Tag;
        verify(&source, &edited);
        let mut edited = page.clone();
        edited.regions.remove(2);
        verify(&source, &edited);
    }

    #[test]
    #[ignore = "Requires the private native crop and its matching review session"]
    fn native_printed_limits_remain_pixel_identical() {
        let directory = std::path::PathBuf::from(std::env::var("HMI_LIMITS_QA_CASE").unwrap());
        let quality: serde_json::Value =
            serde_json::from_slice(&std::fs::read(directory.join("quality.json")).unwrap())
                .unwrap();
        let session: crate::session::Session = serde_json::from_slice(
            &std::fs::read(directory.join("review-session.pivision")).unwrap(),
        )
        .unwrap();
        let mut page = session.pages[0].clone();
        let size = &quality["geometry"]["source_size"];
        let crop = &quality["geometry"]["crop"];
        let f = |arr: &serde_json::Value, i: usize| arr[i].as_u64().unwrap() as f32;
        page.crop = BoxN {
            x: f(crop, 0) / f(size, 0),
            y: f(crop, 1) / f(size, 1),
            w: f(crop, 2) / f(size, 0),
            h: f(crop, 3) / f(size, 1),
        };
        let image = |name: &str| image::open(directory.join(name)).unwrap().into_rgb8();
        let source = image("stage-captured-audit.png");
        let after = image("stage-neutral-fill-v12.png");
        let captured =
            Reference::capture(&source, &page, &Settings::default().operational(), 150_000);
        let (checked, changed) = captured.audit_fixed_limits(&after);
        eprintln!("engineering table QA checked={checked} changed={changed}");
        assert!(checked > 0);
        assert_eq!(changed, 0);
        assert!(!captured
            .remaining(&after)
            .iter()
            .any(|&(_, _, label)| label));
    }
}

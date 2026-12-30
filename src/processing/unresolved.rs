//! Evidence for mandatory analysis not selected for erasure. Discovery never
//! authorizes cleanup; the final native raster must prove these glyphs absent.
use super::*;
use crate::domain_profile::MOS;
mod fixed_limits;

#[derive(Default)]
pub(super) struct Reference {
    readings: Vec<Pending>,
    fixed: Vec<fixed_limits::Table>,
    cells: Vec<UnreadCell>,
    pub points: usize,
    pub limited: bool,
}
struct Pending {
    uid: u64,
    status: bool,
    label: bool,
    ink: Vec<(u32, u32)>,
    background: [u8; 3],
}
struct UnreadCell {
    rect: BoxN,
    points: Vec<(u32, u32)>,
    background: [u8; 3],
}

fn readout_tag(text: &str) -> bool {
    crate::ocr::is_measurement_tag(text)
}

fn context(source: &RgbImage, page: &Page, r: &crate::model::Region) -> bool {
    let Some(rect) = r.rect.clipped_local(page.crop) else {
        return false;
    };
    let (w, h) = source.dimensions();
    let glyph = rect.h * h as f32;
    if r.text.trim().chars().all(|c| c.is_ascii_digit())
        && page.regions.iter().any(|caption| {
            let name = caption.text.to_ascii_uppercase();
            let Some(b) = caption.rect.clipped_local(page.crop) else {
                return false;
            };
            let gap = (rect.x - b.x - b.w) * w as f32;
            let row = (rect.y + rect.h * 0.5 - b.y - b.h * 0.5).abs();
            (name
                .split_whitespace()
                .any(|s| s.trim_end_matches(':') == "COUNT")
                || name.trim_end_matches(':').trim() == MOS)
                && (row <= rect.h.max(b.h) * 0.8 && (-glyph..=glyph * 10.).contains(&gap)
                    || b.y < rect.y
                        && row <= rect.h.max(b.h) * 3.
                        && (b.x + b.w * 0.5 - rect.x - rect.w * 0.5).abs() <= b.w * 0.6)
        })
    {
        return true;
    }
    let tag = page.regions.iter().any(|t| {
        t.kind == Kind::Tag
            && t.confidence.unwrap_or(0.) >= 0.85
            && readout_tag(&t.text)
            && t.rect.clipped_local(page.crop).is_some_and(|t| {
                t.y < rect.y
                    && (rect.y - t.y - t.h).abs() <= rect.h.max(t.h) * 4.
                    && (t.x + t.w * 0.5 - rect.x - rect.w * 0.5).abs() * w as f32 <= glyph * 6.
            })
    });
    let unit = page.regions.iter().any(|u| {
        u.kind == Kind::Unit
            && u.rect.clipped_local(page.crop).is_some_and(|u| {
                (u.y + u.h * 0.5 - rect.y - rect.h * 0.5).abs() <= rect.h.max(u.h) * 0.65
                    && u.x >= rect.x + rect.w - rect.w * 0.2
                    && (u.x - rect.x - rect.w) * w as f32 <= glyph * 4.
            })
    });
    let table = page.regions.iter().any(|caption| {
        crate::numeric::is_level_table_caption(&caption.text)
            && caption.rect.clipped_local(page.crop).is_some_and(|c| {
                c.x < rect.x
                    && (c.y + c.h * 0.5 - rect.y - rect.h * 0.5).abs() <= c.h.max(rect.h) * 0.65
            })
            && page.regions.iter().any(|heading| {
                crate::numeric::is_level_table_heading(&heading.text)
                    && heading.rect.clipped_local(page.crop).is_some_and(|t| {
                        t.y < rect.y
                            && rect.y - t.y <= rect.h.max(t.h) * 16.
                            && (t.x + t.w * 0.5 - rect.x - rect.w * 0.5).abs() <= t.w
                    })
            })
    });
    let embedded_unit = crate::numeric::parse_numeric_reading(&r.text)
        .is_some_and(|p| p.has_unit_suffix)
        || r.text.trim().char_indices().skip(1).any(|(index, _)| {
            let (prefix, suffix) = r.text.trim().split_at(index);
            prefix
                .chars()
                .all(|c| c.is_ascii_digit() || "Oo.,+-− ".contains(c))
                && (crate::numeric::is_known_unit(suffix) || matches!(suffix, "m" | "lp"))
        });
    table
        || tag
            && (unit
                || embedded_unit
                || crate::ocr::discrete_fields::bright_frame(source, rect).is_some())
}

fn pending(source: &RgbImage, page: &Page, r: &crate::model::Region) -> Option<(bool, bool)> {
    if r.manual
        || r.confidence.unwrap_or(0.) < 0.85
        || crate::safety::is_safety(r)
        || r.kind == Kind::Protect
        || region_is_removable(r, page, &Settings::default().operational())
    {
        return None;
    }
    let text = r.text.trim();
    if matches!(r.kind, Kind::Value | Kind::Label) {
        let suffix = text
            .trim_start_matches(|c: char| c.is_ascii_digit() || "+-−.,".contains(c))
            .trim();
        let decimal = text.contains(['.', ',']) && text.chars().any(|c| c.is_ascii_digit());
        if decimal
            && !suffix.is_empty()
            && suffix.len() <= 14
            && suffix
                .chars()
                .all(|c| c.is_alphanumeric() || "%°/³".contains(c))
            && (crate::numeric::is_known_unit(suffix)
                || r.rect.clipped_local(page.crop).is_some_and(|rect| {
                    crate::ocr::discrete_fields::bright_frame(source, rect).is_some()
                }))
        {
            return Some((false, r.kind == Kind::Label));
        }
    }
    // SET @ explicitly identifies a numeric readout, even on the bare canvas.
    // A compound that could not be safely split must not silently pass QA.
    if r.kind == Kind::Label
        && (crate::numeric::setpoint_reading(text).is_some()
            || crate::numeric::setpoint_pair(text).is_some())
    {
        return Some((false, true));
    }
    if r.kind == Kind::Label
        && crate::numeric::level_table_reading(text).is_some()
        && page.regions.iter().any(|heading| {
            heading.confidence.unwrap_or(0.) >= 0.85
                && crate::numeric::is_level_table_heading(&heading.text)
                && heading.rect.y < r.rect.y
                && r.rect.y - heading.rect.y <= r.rect.h.max(heading.rect.h) * 16.
                && (heading.rect.x + heading.rect.w * 0.5 - r.rect.x - r.rect.w * 0.5).abs()
                    <= heading.rect.w
        })
    {
        return Some((false, true));
    }
    if r.kind == Kind::Label
        && text.split_once('-').is_some_and(|(a, b)| {
            a.len() >= 2
                && b.len() >= 2
                && a.bytes().all(|c| c.is_ascii_digit())
                && b.bytes().all(|c| c.is_ascii_digit())
        })
    {
        return None;
    }
    if r.kind == Kind::Status && text.eq_ignore_ascii_case("BAD") {
        let rect = r.rect.clipped_local(page.crop)?;
        if crate::ocr::proven_bad_field(
            source,
            rect,
            page.regions
                .iter()
                .filter(|t| {
                    t.kind == Kind::Tag
                        && t.confidence.unwrap_or(0.) >= 0.85
                        && readout_tag(&t.text)
                })
                .filter_map(|t| t.rect.clipped_local(page.crop)),
        )
        .is_some()
        {
            return Some((true, false));
        }
    }
    if matches!(r.kind, Kind::Label | Kind::Status)
        && (crate::numeric::discrete_state_key(text).is_some() || text == "TRIF")
    {
        let rect = r.rect.clipped_local(page.crop)?;
        if crate::ocr::digital_state_field(
            source,
            if text == "TRIF" { "TRIP" } else { text },
            rect,
            page.regions
                .iter()
                .filter(|t| t.kind == Kind::Tag && crate::ocr::is_digital_state_tag(&t.text))
                .filter_map(|t| t.rect.clipped_local(page.crop)),
        )
        .is_some()
        {
            return Some((true, false));
        }
    }
    let lexical = crate::numeric::parse_numeric_reading(text).is_some()
        || text
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit() || c == 'O')
            && text.chars().count() <= 12
            && text
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".,+- %/".contains(c));
    if matches!(r.kind, Kind::Value | Kind::Label) && lexical && context(source, page, r) {
        return Some((false, r.kind == Kind::Label));
    }
    (r.kind == Kind::Status
        && crate::numeric::is_dynamic_status_text(text)
        && context(source, page, r))
    .then_some((true, false))
}

impl Reference {
    pub fn capture(source: &RgbImage, page: &Page, settings: &Settings, budget: usize) -> Self {
        let mut result = Self::default();
        if !settings.remove_values && !settings.remove_dynamic_status {
            return result;
        }
        let (w, h) = source.dimensions();
        for r in &page.regions {
            let Some((status, label)) = pending(source, page, r) else {
                continue;
            };
            if status && !settings.remove_dynamic_status || !status && !settings.remove_values {
                continue;
            }
            let Some(rect) = r.rect.clipped_local(page.crop) else {
                continue;
            };
            // An intact static table has the opposite QA contract: a single
            // changed pixel is damage. Bound lossless snapshots to 1 MiB.
            // Further candidates follow the existing unresolved audit.
            if label && result.fixed.len() < 4 {
                if let Some(table) = fixed_limits::Table::capture(source, page, r) {
                    result.fixed.push(table);
                    continue;
                }
            }
            let (a, b, c, d) = rect.to_pixel_rect(w, h);
            let area = u64::from(c - a) * u64::from(d - b);
            if area > 65_536 {
                result.limited = true;
                continue;
            }
            let guards: Vec<_> = page
                .regions
                .iter()
                .filter(|g| {
                    g.uid != r.uid
                        && (g.kind == Kind::Protect
                            || g.kind == Kind::Unit
                            || crate::safety::is_safety(g)
                            || g.manual && !g.remove)
                })
                .filter_map(|g| g.rect.clipped_local(page.crop))
                .collect();
            let mut ink = Vec::new();
            let background = crate::ocr::discrete_fields::bright_frame(source, rect)
                .map(|field| {
                    let (a, b, c, d) = field.to_pixel_rect(w, h);
                    dominant(&imageops::crop_imm(source, a, b, c - a, d - b).to_image())
                })
                .unwrap_or_else(|| dominant(source));
            for y in b..d {
                for x in a..c {
                    let p = source.get_pixel(x, y).0;
                    if color_dist(p, background) >= 18.
                        && !guards.iter().any(|g| {
                            g.contains((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32)
                        })
                    {
                        ink.push((x, y));
                    }
                }
            }
            if result.points + ink.len() > budget {
                result.limited = true;
                continue;
            }
            if ink.len() >= 3 {
                result.points += ink.len();
                result.readings.push(Pending {
                    uid: r.uid,
                    status,
                    label,
                    ink,
                    background,
                });
            }
        }
        if settings.remove_dynamic_status {
            let local: Vec<_> = page
                .regions
                .iter()
                .filter_map(|r| {
                    let mut r = r.clone();
                    r.rect = r.rect.clipped_local(page.crop)?;
                    r.number_bbox = r.number_bbox.and_then(|b| b.clipped_local(page.crop));
                    Some(r)
                })
                .collect();
            let (cells, overflow) = crate::ocr::proven_unread_cells(source, &local);
            result.limited |= overflow;
            for cell in cells {
                let (a, b, c, d) = cell.to_pixel_rect(w, h);
                let field = crate::ocr::discrete_fields::bright_frame(source, cell).unwrap_or(cell);
                let (l, t, r, bot) = field.to_pixel_rect(w, h);
                let quiet: Vec<_> = [b + (d - b) / 3, b + (d - b) / 2, b + (d - b) * 2 / 3]
                    .into_iter()
                    .flat_map(|y| {
                        (a.saturating_sub((d - b) * 6)..a).map(move |x| source.get_pixel(x, y).0)
                    })
                    .filter(|p| luma(*p) >= 200 && px_sat(*p) <= 80)
                    .collect();
                let background = if field != cell {
                    dominant(&imageops::crop_imm(source, l, t, r - l, bot - t).to_image())
                } else {
                    median_rgb_of(&quiet, crate::cv::Tone::for_region(source, cell).canvas())
                };
                let mut points = Vec::new();
                for y in b..d {
                    for x in a..c {
                        points.push((x, y));
                    }
                }
                if result.points + points.len() > budget {
                    result.limited = true;
                    continue;
                }
                if points.len() >= 3 {
                    result.points += points.len();
                    result.cells.push(UnreadCell {
                        rect: cell.global(page.crop),
                        points,
                        background,
                    });
                }
            }
        }
        result
    }
    pub(super) fn audit_fixed_limits(&self, image: &RgbImage) -> (usize, usize) {
        self.fixed
            .iter()
            .map(|table| table.audit(image))
            .fold((0, 0), |(n, d), (a, b)| (n + a, d + b))
    }
    pub fn unread_cells_remaining(&self, image: &RgbImage) -> Vec<(BoxN, usize)> {
        self.cells
            .iter()
            .filter_map(|cell| {
                let retained: Vec<_> = cell
                    .points
                    .iter()
                    .copied()
                    .filter(|&(x, y)| color_dist(image.get_pixel(x, y).0, cell.background) >= 12.)
                    .collect();
                let count = retained.len();
                (count >= 3
                    && (count * 100 >= cell.points.len() * 12
                        || fringes::coherent(retained.into_iter(), 3)))
                .then_some((cell.rect, count))
            })
            .collect()
    }
    pub fn remaining(self, image: &RgbImage) -> Vec<(u64, bool, bool)> {
        self.readings
            .into_iter()
            .filter_map(
                |Pending {
                     uid,
                     status,
                     label,
                     ink,
                     background,
                 }| {
                    let retained: Vec<_> = ink
                        .iter()
                        .copied()
                        .filter(|&(x, y)| color_dist(image.get_pixel(x, y).0, background) >= 12.)
                        .collect();
                    (retained.len() >= 3
                        && retained.len() * 100 >= ink.len() * 12
                        && fringes::coherent(retained.into_iter(), 3))
                    .then_some((uid, status, label))
                },
            )
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unresolved_setpoint_pair_requires_review_without_removing_the_label() {
        let source = RgbImage::from_pixel(600, 300, Rgb([192; 3]));
        let page = Page::new(
            0,
            "set".into(),
            crate::model::Source::Image("unused".into()),
        );
        let mut r = crate::model::Region {
            uid: 1,
            kind: Kind::Label,
            text: "SET @ -0.02/0.12".into(),
            rect: BoxN {
                x: 0.2,
                y: 0.3,
                w: 0.24,
                h: 0.06,
            },
            number_bbox: None,
            numeric_only: false,
            manual: false,
            remove: false,
            removal_requested: false,
            independently_confirmed: false,
            confidence: Some(0.99),
            review_choice: None,
        };
        assert_eq!(pending(&source, &page, &r), Some((false, true)));
        for text in ["SET @", "SET @ P-21/22", "FLOW m3/hr"] {
            r.text = text.into();
            assert_eq!(pending(&source, &page, &r), None);
        }
    }

    #[test]
    fn an_unread_gray_mode_has_source_coordinates_and_cannot_hide_a_new_dark_glyph_or_rim() {
        let mut source = RgbImage::from_pixel(1000, 500, Rgb([192; 3]));
        for y in 200..270 {
            for x in 200..620 {
                source.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        for y in 215..255 {
            for x in 470..510 {
                source.put_pixel(x, y, Rgb([128; 3]));
            }
        }
        for y in 224..246 {
            for x in [479, 480, 499, 500] {
                source.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        let make = |uid: u64, kind: Kind, text: &str, x: f32, y: f32, w: f32, h: f32| {
            crate::model::Region {
                uid,
                kind,
                text: text.into(),
                rect: BoxN {
                    x: x / 1000.,
                    y: y / 500.,
                    w: w / 1000.,
                    h: h / 500.,
                },
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: false,
                removal_requested: false,
                review_choice: None,
            }
        };
        let mut page = Page::new(
            0,
            "unread mode".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions = vec![
            make(1, Kind::Unit, "Bar", 350_f32, 220_f32, 45_f32, 30_f32),
            make(2, Kind::Tag, "PDRC-1001-01", 330., 165., 160., 25.),
        ];
        let capture =
            || Reference::capture(&source, &page, &Settings::default().operational(), 20_000);
        assert_eq!(capture().unread_cells_remaining(&source).len(), 1);
        let mut clean = source.clone();
        for y in 213..257 {
            for x in 468..512 {
                clean.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        assert!(capture().unread_cells_remaining(&clean).is_empty());
        for y in 224..246 {
            clean.put_pixel(479, y, Rgb([20; 3]));
        }
        assert_eq!(
            capture().unread_cells_remaining(&clean).len(),
            1,
            "A new dark glyph cannot replace the source's white letter undetected"
        );
    }
    #[test]
    fn unselected_numeric_ink_is_a_localized_block_but_static_ids_units_and_kept_edits_are_not() {
        let mut source = RgbImage::from_pixel(600, 300, Rgb([192; 3]));
        for y in 130..170 {
            for x in 170..410 {
                source.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        for y in 138..162 {
            for x in 200..220 {
                source.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        let mut page = Page::new(
            0,
            "unresolved field".into(),
            crate::model::Source::Image("unused".into()),
        );
        let rect = |x: f32, y: f32, w: f32, h: f32| BoxN {
            x: x / 600.,
            y: y / 300.,
            w: w / 600.,
            h: h / 300.,
        };
        let r = crate::model::Region {
            uid: 1,
            kind: Kind::Value,
            text: "0.0".into(),
            rect: rect(195., 135., 40., 30.),
            number_bbox: None,
            numeric_only: true,
            manual: false,
            remove: false,
            removal_requested: false,
            independently_confirmed: false,
            confidence: Some(0.99),
            review_choice: None,
        };
        page.regions = vec![
            r.clone(),
            crate::model::Region {
                uid: 2,
                kind: Kind::Tag,
                text: "PI-1001-01".into(),
                rect: rect(200., 105., 100., 20.),
                ..r.clone()
            },
        ];
        let plain = RgbImage::from_pixel(600, 300, Rgb([192; 3]));
        let mut context_page = page.clone();
        context_page.regions[1].kind = Kind::Label;
        context_page.regions[1].rect = rect(110., 135., 80., 30.);
        let mut digit = r.clone();
        digit.text = "7".into();
        for name in ["COUNT", "MOS:"] {
            context_page.regions[1].text = name.into();
            assert_eq!(pending(&plain, &context_page, &digit), Some((false, false)));
        }
        context_page.regions[1].text = "SYSTEM".into();
        assert_eq!(pending(&plain, &context_page, &digit), None);
        digit.kind = Kind::Label;
        digit.text = "0.1MVAR".into();
        assert_eq!(pending(&plain, &context_page, &digit), Some((false, true)));
        let capture =
            || Reference::capture(&source, &page, &Settings::default().operational(), 10_000);
        assert_eq!(capture().remaining(&source), vec![(1, false, false)]);
        let mut clean = source.clone();
        for y in 138..162 {
            for x in 200..220 {
                clean.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        assert!(capture().remaining(&clean).is_empty());
        page.regions[0].manual = true;
        assert!(
            Reference::capture(&source, &page, &Settings::default().operational(), 10_000)
                .remaining(&source)
                .is_empty()
        );
        page.regions[0] = crate::model::Region {
            kind: Kind::Label,
            text: "1001-039".into(),
            ..r
        };
        assert!(
            Reference::capture(&source, &page, &Settings::default().operational(), 10_000)
                .remaining(&source)
                .is_empty()
        );
    }
}

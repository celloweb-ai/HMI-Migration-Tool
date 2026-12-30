//! Source-proved selectors when OCR returned the caption but missed the buttons.
use super::*;
use crate::domain_profile::{LCP, UCP};

type Bounds = (usize, usize, usize, usize);

/// An automatic MODULE box may extend past the blank gap and into the
/// initial C of a proved CTRL selector. Clip this local guard only when a
/// dark stroke crosses its right edge and the entire gap is canvas.
pub(super) fn module_guard(
    img: &RgbImage,
    r: &crate::model::Region,
    bounds: Bounds,
    prefixes: &[(u32, u32, u32, u32)],
    canvas: [u8; 3],
) -> Bounds {
    let (left, top, right, bottom) = bounds;
    let height = bottom.saturating_sub(top);
    if prefixes.is_empty()
        || r.kind != Kind::Label
        || r.manual
        || r.remove
        || r.removal_requested
        || r.review_choice.is_some()
        || !r.confidence.is_some_and(|c| c >= 0.9)
        || height < 10
        || right + 1 >= img.width() as usize
    {
        return bounds;
    }
    let mut words = r.text.split_whitespace();
    if !words
        .next()
        .is_some_and(|s| s.eq_ignore_ascii_case("MODULE"))
        || !words.next().is_some_and(|s| {
            s.len() <= 5
                && s.bytes().all(|b| b.is_ascii_alphanumeric())
                && s.bytes().any(|b| b.is_ascii_digit())
        })
        || words.next().is_some()
    {
        return bounds;
    }

    let pixel = |x: usize, y: usize| img.get_pixel(x as u32, y as u32).0;
    let gap = (height / 6).max(2);
    for &(x, y, end, base) in prefixes {
        let (x, y, end, base) = (x as usize, y as usize, end as usize, base as usize);
        if x < left + height * 2
            || x + gap >= right
            || right - x > height * 3 / 4
            || end < x + height * 2
            || (top + bottom).abs_diff(y + base) > height / 2
        {
            continue;
        }
        let clear_gap = (top.min(y)..bottom.max(base)).all(|row| {
            (x - gap..=x + gap).all(|col| {
                pixel(col, row)
                    .into_iter()
                    .zip(canvas)
                    .all(|(a, b)| a.abs_diff(b) <= 8)
            })
        });
        let caption_ink =
            (top..bottom).any(|row| (x - height..x - gap).any(|col| luma(pixel(col, row)) < 145));
        let crossing = (top.max(y)..bottom.min(base))
            .filter(|&row| (right - 1..=right + 1).all(|col| luma(pixel(col, row)) < 125))
            .count();
        if clear_gap && caption_ink && crossing >= gap {
            return (left, top, x - 1, bottom);
        }
    }
    bounds
}

pub(super) struct SelectorRow {
    pub prefix_index: usize,
    pub caption: BoxN,
    pub buttons: [BoxN; 2],
    pub bounds: BoxN,
}

pub(super) fn contains(outer: BoxN, inner: BoxN, size: (u32, u32)) -> bool {
    let (a, b, c, d) = outer.to_pixel_rect(size.0, size.1);
    let (x0, y0, x1, y1) = inner.to_pixel_rect(size.0, size.1);
    x0 + 1 >= a && y0 + 1 >= b && x1 <= c.saturating_add(1) && y1 <= d.saturating_add(1)
}

impl SelectorRow {
    /// Overlapping OCR tiles may report the same button twice, with one
    /// rectangle extending through the bevel into the gap or the next button.
    /// Require a second, contained reading on the same source-proved frame.
    pub(super) fn duplicate_label(
        &self,
        page: &Page,
        label: &crate::model::Region,
        rect: BoxN,
        size: (u32, u32),
    ) -> bool {
        if label.kind != Kind::Label
            || protected(label)
            || label.review_choice.is_some()
            || label.confidence.unwrap_or_default() < 0.85
            || !navigation_name(&label.text)
            || crate::numeric::is_known_unit(&label.text)
            || crate::numeric::is_operational_state(&label.text)
            || !contains(self.bounds, rect, size)
        {
            return false;
        }
        let [first, second] = self.buttons;
        let (left, top, right, bottom) = first.to_pixel_rect(size.0, size.1);
        let (a, b, c, d) = rect.to_pixel_rect(size.0, size.1);
        let next = second.to_pixel_rect(size.0, size.1).0;
        let height = d - b;
        if !first.contains_center(rect)
            || a + 1 < left
            || b + 1 < top
            || d > bottom + 1
            || c <= right
            || c - right > height / 3 + 1
            || c.saturating_sub(next) > height / 6 + 1
        {
            return false;
        }
        page.regions.iter().any(|r| {
            r.uid != label.uid
                && r.kind == Kind::Label
                && !protected(r)
                && r.review_choice.is_none()
                && r.confidence.unwrap_or_default() >= 0.85
                && r.text.trim().eq_ignore_ascii_case(label.text.trim())
                && r.rect
                    .clipped_local(page.crop)
                    .is_some_and(|anchor| contains(first, anchor, size) && anchor.iou(rect) >= 0.70)
        })
    }

    /// A recognized button can include the last dot of the preceding
    /// caption. Admit only that left overhang, inside the proved row.
    pub(super) fn owns_label(
        &self,
        prefix: &crate::model::Region,
        label: &crate::model::Region,
        rect: BoxN,
        size: (u32, u32),
    ) -> bool {
        if self.buttons.iter().any(|&b| contains(b, rect, size)) {
            return true;
        }
        if !prefix
            .text
            .split_whitespace()
            .collect::<String>()
            .eq_ignore_ascii_case("CTRL:")
            || protected(label)
            || label.review_choice.is_some()
            || label.confidence.unwrap_or_default() < 0.85
            || !navigation_name(&label.text)
            || crate::numeric::is_known_unit(&label.text)
            || crate::numeric::is_operational_state(&label.text)
            || !self.buttons[0].contains_center(rect)
            || !contains(self.bounds, rect, size)
        {
            return false;
        }
        let (left, top, right, bottom) = self.buttons[0].to_pixel_rect(size.0, size.1);
        let (a, b, c, d) = rect.to_pixel_rect(size.0, size.1);
        a < left && left - a <= (d - b) / 3 && b >= top && d <= bottom && c <= right
    }
}

/// The caller has already proved the two station frames. An automatic OCR
/// square entirely inside an explicitly read CTRL colon may be the colon's
/// duplicated dot, not an independently protected process indication.
pub(super) fn colon_shadow(
    prefix: &crate::model::Region,
    caption: BoxN,
    shadow: &crate::model::Region,
    rect: BoxN,
    size: (u32, u32),
) -> bool {
    let text = prefix
        .text
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>();
    if prefix.kind != Kind::Label
        || protected(prefix)
        || prefix.confidence.unwrap_or(0.) < 0.85
        || !text.eq_ignore_ascii_case("CTRL:")
        || !(shadow.kind == Kind::Label
            || shadow.kind == Kind::Value
                && shadow.text.trim() == "1"
                && !shadow.independently_confirmed)
        || protected(shadow)
        || !matches!(shadow.text.trim(), ":" | "■" | "I" | "1")
    {
        return false;
    }
    let (a, b, c, d) = caption.to_pixel_rect(size.0, size.1);
    let (x0, y0, x1, y1) = rect.to_pixel_rect(size.0, size.1);
    let glyph = d - b;
    // A dot can be returned as an I. Never discharge a real letter or
    // another interior symbol: require a square on the trailing colon.
    if matches!(shadow.text.trim(), "I" | "1")
        && (c.abs_diff(x0) * 2 > glyph || (x1 - x0).abs_diff(y1 - y0) > 2)
    {
        return false;
    }
    // Independent detector boxes can include the dot's antialiasing halo
    // a few pixels beyond the complete caption's box.
    let halo = (glyph / 12).clamp(1, 4);
    x0 >= a
        && y0 >= b
        && x1 <= c + halo
        && y1 <= d + halo
        && (y1 - y0) * 2 <= glyph
        && (x1 - x0) * 5 <= glyph * 2
}

/// A source-proved two-button row can have several OCR boxes for the same
/// caption or the first letter of a fully read button. Those boxes must join
/// the removal group; treating them as unrelated protected text leaves the
/// identical source glyph behind. Commands and explicit decisions stay out.
pub(super) fn row_shadow(
    prefix: &crate::model::Region,
    buttons: [BoxN; 2],
    page: &Page,
    shadow: &crate::model::Region,
    rect: BoxN,
    size: (u32, u32),
) -> bool {
    let text = prefix.text.split_whitespace().collect::<String>();
    if prefix.kind != Kind::Label
        || protected(prefix)
        || !matches!(text.to_ascii_uppercase().as_str(), "CTRL" | "CTRL:")
        || prefix.confidence.unwrap_or_default() < 0.95
        || shadow.uid == prefix.uid
        || shadow.kind != Kind::Label
        || protected(shadow)
        || shadow.review_choice.is_some()
        || command_name(&shadow.text)
        || crate::numeric::is_known_unit(&shadow.text)
        || crate::safety::semantic_kind(&shadow.text).is_some()
        || shadow.confidence.unwrap_or_default() > prefix.confidence.unwrap_or_default()
    {
        return false;
    }
    let Some(caption) = prefix.rect.clipped_local(page.crop) else {
        return false;
    };
    let (a, b, c, d) = caption.to_pixel_rect(size.0, size.1);
    let (l, t, u, v) = rect.to_pixel_rect(size.0, size.1);
    let glyph = (d - b).max(1);
    let margin = glyph / 3;
    // A second OCR pass can merge the colon with the leading bevel of
    // the first selector and call it "1". Accept that extra width only
    // for a second reading of the same prefix, never for a real command.
    let right_margin = if text.eq_ignore_ascii_case("CTRL:")
        && shadow.text.trim().eq_ignore_ascii_case("CTRL1")
        && a.abs_diff(l) <= margin
        && !buttons[0].contains_center(rect)
        && buttons[0].to_pixel_rect(size.0, size.1).0.abs_diff(c) <= margin
    {
        glyph / 2
    } else {
        margin
    };
    let inside_caption =
        l + margin >= a && t + margin >= b && u <= c + right_margin && v <= d + margin;
    let duplicate_caption = inside_caption
        && rect.iou(caption) >= 0.55
        && (u - l) * 4 <= (c - a) * 5
        && (v - t) * 5 <= glyph * 6;
    let weak_fragment =
        shadow.confidence.unwrap_or_default() < 0.85 && contains(caption, rect, size);
    if duplicate_caption || weak_fragment {
        return true;
    }
    let word = shadow.text.trim().to_ascii_uppercase();
    if !(1..=2).contains(&word.len()) || !word.chars().all(|c| c.is_ascii_uppercase()) {
        return false;
    }
    buttons.iter().any(|&button| {
        button.contains_center(rect)
            && page.regions.iter().any(|name| {
                name.kind == Kind::Label
                    && !protected(name)
                    && name.confidence.unwrap_or_default() >= 0.95
                    && name.confidence.unwrap_or_default() > shadow.confidence.unwrap_or_default()
                    && navigation_name(&name.text)
                    && name.text.trim().to_ascii_uppercase().starts_with(&word)
                    && name.rect.clipped_local(page.crop).is_some_and(|full| {
                        if !button.contains_center(full) || !full.contains_center(rect) {
                            return false;
                        }
                        let (x, y, r, bottom) = full.to_pixel_rect(size.0, size.1);
                        l + margin >= x
                            && t + margin >= y
                            && u <= r + margin
                            && v <= bottom + margin
                    })
            })
    })
}

fn normalized((a, b, c, d): Bounds, size: (usize, usize)) -> BoxN {
    BoxN {
        x: a as f32 / size.0 as f32,
        y: b as f32 / size.1 as f32,
        w: (c - a) as f32 / size.0 as f32,
        h: (d - b) as f32 / size.1 as f32,
    }
}

fn protected(region: &crate::model::Region) -> bool {
    matches!(region.kind, Kind::Protect | Kind::Tag | Kind::Unit)
        || crate::safety::is_safety(region)
        || region.text.trim().eq_ignore_ascii_case("SIS")
        || region.manual
        || region.review_choice == Some(crate::model::ReviewChoice::Keep)
}

/// Read final pixels as well as metadata. A removed occurrence is not a
/// finding merely because its OCR record is retained in the inventory.
pub(super) fn evidence(
    img: &RgbImage,
    page: &Page,
    patterns: &[String],
    source_controls: &[u64],
) -> Vec<(usize, BoxN, usize)> {
    let canvas = station_canvas(img);
    let proved = rows(img, page);
    let mut found = Vec::new();
    let count_ink = |rect: BoxN, require_contrast: bool| {
        let (x0, y0, x1, y1) = rect.to_pixel_rect(img.width(), img.height());
        // A thin line continuing on both sides of a cleared button is a
        // process border. Do not forgive surviving letters above/below it.
        let pad = (y1 - y0) / 2;
        let crossing = |y: u32| {
            x0 > pad
                && x1 + pad < img.width()
                && pad > 2
                && (x0 - pad..x1 + pad)
                    .all(|x| luma(img.get_pixel(x, y).0).abs_diff(luma(canvas)) >= 10)
        };
        let lines = (y0..y1).filter(|&y| crossing(y)).count() as u32;
        let mut count = 0;
        let (mut darkest, mut lightest) = (u8::MAX, 0);
        for y in y0..y1 {
            if lines > 0 && lines * 3 < y1 - y0 && crossing(y) {
                continue;
            }
            for x in x0..x1 {
                let p = img.get_pixel(x, y).0;
                darkest = darkest.min(luma(p));
                lightest = lightest.max(luma(p));
                count += usize::from(p.iter().zip(canvas).any(|(a, b)| a.abs_diff(b) >= 10));
            }
        }
        if require_contrast && lightest.saturating_sub(darkest) < 10 {
            0
        } else {
            count
        }
    };
    for row in &proved {
        let pixels = count_ink(row.bounds, false);
        if pixels >= 6 {
            found.push((row.prefix_index, row.bounds, pixels));
        }
    }
    // The left selector may already have been erased. Its OCR provenance
    // plus a surviving framed peer still requires review.
    for (index, peer) in page.regions.iter().enumerate() {
        if peer.kind != Kind::Label
            || protected(peer)
            || !navigation_name(&peer.text)
            || crate::safety::semantic_kind(&peer.text).is_some()
            || crate::numeric::is_known_unit(&peer.text)
            || crate::numeric::is_operational_state(&peer.text)
        {
            continue;
        }
        let Some(rect) = peer.rect.clipped_local(page.crop) else {
            continue;
        };
        let (x, y, c, d) = rect.to_pixel_rect(img.width(), img.height());
        if page.regions.iter().any(|prefix| {
            let text: String = prefix.text.split_whitespace().collect();
            text.to_ascii_uppercase()
                .strip_prefix("CTRL:")
                .is_some_and(navigation_name)
                && prefix.kind == Kind::Label
                && !protected(prefix)
                && prefix.rect.clipped_local(page.crop).is_some_and(|b| {
                    let gap = (rect.x - b.x - b.w) * img.width() as f32;
                    (b.y - rect.y).abs() < b.h.max(rect.h)
                        && gap >= 0.
                        && gap <= rect.h * img.height() as f32 * 3.
                })
        }) && control_frame(
            img,
            (x as usize, y as usize, c as usize, d as usize),
            canvas,
        )
        .is_some()
            && !proved.iter().any(|r| r.bounds.iou(rect) > 0.)
        {
            let pixels = count_ink(rect, true);
            if pixels >= 6 {
                found.push((index, rect, pixels));
            }
        }
    }
    for (index, rect) in station_control_candidates(img, page, patterns) {
        if proved.iter().any(|row| row.bounds.iou(rect) > 0.)
            || page.regions.iter().any(|region| {
                protected(region)
                    && region
                        .rect
                        .clipped_local(page.crop)
                        .is_some_and(|p| p.iou(rect) > 0.)
            })
        {
            continue;
        }
        let pixels = count_ink(rect, true);
        if pixels >= 6 {
            found.push((index, rect, pixels));
        }
    }
    // Once the caption and one button have disappeared, the remaining
    // button cannot prove a pair on its own. Recheck the interior of the
    // button names actually selected on the source, in final coordinates.
    // Stay off the bevel and do not report a second box for the same ink.
    for (index, r) in page.regions.iter().enumerate() {
        if r.kind != Kind::Label
            || !source_controls.contains(&r.uid)
            || protected(r)
            || !navigation_name(&r.text)
            || crate::numeric::is_known_unit(&r.text)
            || crate::numeric::is_operational_state(&r.text)
            || r.text.trim().eq_ignore_ascii_case("CTRL")
        {
            continue;
        }
        let Some(rect) = r.rect.clipped_local(page.crop) else {
            continue;
        };
        if found.iter().any(|(_, b, _)| b.iou(rect) > 0.)
            || !page.regions.iter().any(|prefix| {
                prefix.kind == Kind::Label
                    && source_controls.contains(&prefix.uid)
                    && !protected(prefix)
                    && prefix
                        .text
                        .trim()
                        .trim_end_matches(':')
                        .trim_end()
                        .eq_ignore_ascii_case("CTRL")
                    && prefix.rect.clipped_local(page.crop).is_some_and(|p| {
                        p.x < rect.x
                            && (p.y - rect.y).abs() < p.h.max(rect.h)
                            && rect.x - p.x - p.w <= 0.12
                    })
            })
            || page.regions.iter().any(|other| {
                protected(other)
                    && other
                        .rect
                        .clipped_local(page.crop)
                        .is_some_and(|b| b.iou(rect) > 0.)
            })
        {
            continue;
        }
        let inner = BoxN {
            x: rect.x + rect.w * 0.15,
            y: rect.y + rect.h * 0.15,
            w: rect.w * 0.7,
            h: rect.h * 0.7,
        };
        let pixels = count_ink(inner, true);
        if pixels >= 6 {
            found.push((index, rect, pixels));
        }
    }
    found
}

/// Prefer text concordance whenever OCR supplied a complete merged reading.
/// Pixel geometry must not bypass an inconsistent or protected OCR occurrence.
fn has_compound(page: &Page, prefix: BoxN) -> bool {
    page.regions.iter().any(|r| {
        if !r
            .rect
            .clipped_local(page.crop)
            .is_some_and(|r| r.iou(prefix) > 0.)
        {
            return false;
        }
        let text = r
            .text
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_ascii_uppercase();
        text.strip_prefix("CTRL:").is_some_and(|name| {
            (3..=8).contains(&name.len()) && name.chars().all(|c| c.is_ascii_uppercase())
        })
    })
}

pub(super) fn rows(img: &RgbImage, page: &Page) -> Vec<SelectorRow> {
    let size = (img.width() as usize, img.height() as usize);
    if size.0 < 80 || size.1 < 80 {
        return Vec::new();
    }
    let mut result = Vec::new();
    for (index, region) in page.regions.iter().enumerate() {
        let text = region
            .text
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_ascii_uppercase();
        let Some(rect) = region.rect.clipped_local(page.crop) else {
            continue;
        };
        let compound = text
            .strip_prefix("CTRL:")
            .filter(|name| navigation_name(name));
        if region.kind != Kind::Label
            || protected(region)
            || region.confidence.unwrap_or(0.) < 0.85
            || (compound.is_none()
                && (text.trim_end_matches(':') != "CTRL" || has_compound(page, rect)))
        {
            continue;
        }
        let canvas = crate::cv::Tone::for_region(img, rect).canvas();
        let (x0, y0, x1, y1) = rect.to_pixel_rect(size.0 as u32, size.1 as u32);
        let prefix = (x0 as usize, y0 as usize, x1 as usize, y1 as usize);
        // For a merged caption search from the observed left edge. The
        // physical frames, never the string width, establish the split.
        let Some(frames) = frames_after(img, prefix, canvas, compound.is_some()) else {
            continue;
        };
        let buttons = frames.map(|frame| normalized(frame, size));
        // G18 control-authority selector. When OCR merges the first
        // name into CTRL or clips a two-letter prefix, the complementary
        // buttons still have matching physical dimensions and text baselines.
        let [a, b] = frames;
        let matched_pair = rect.x >= 0.70
            && rect.y <= 0.30
            && (a.2 - a.0).abs_diff(b.2 - b.0) <= 4
            && a.1.abs_diff(b.1) <= 3
            && a.3.abs_diff(b.3) <= 3
            && frames.iter().all(|&(l, t, r, bottom)| {
                let h = bottom - t;
                let w = r - l;
                if w < 2 * h || w > 4 * h {
                    return false;
                }
                let bright = |x, y| luma(img.get_pixel(x as u32, y as u32).0);
                let bg = bright(l + w / 16, t + h / 2);
                let contrast = |x, y| bright(x, y).abs_diff(bg) > 60;
                (l + w / 5..r - w / 5)
                    .filter(|&x| (t + h / 5..bottom - h / 5).any(|y| contrast(x, y)))
                    .count()
                    * 4
                    >= w
                    && (t + h / 4..bottom - h / 4)
                        .all(|y| !contrast(l + w / 16, y) && !contrast(r - w / 16, y))
            });
        let named_pair = buttons.iter().all(|button| {
            page.regions.iter().any(|r| {
                r.kind == Kind::Label
                    && !protected(r)
                    && r.confidence.unwrap_or(0.) >= 0.85
                    && navigation_name(&r.text)
                    && r.rect
                        .clipped_local(page.crop)
                        .is_some_and(|rect| button.contains_center(rect))
            })
        });
        if compound.is_none() && prefix.2 > frames[0].0 && !matched_pair && !named_pair {
            continue;
        }
        if compound.is_some() {
            if prefix.2 <= frames[0].0
                || prefix.2 > frames[1].0
                || page.regions.iter().enumerate().any(|(i, r)| {
                    i != index
                        && r.rect
                            .clipped_local(page.crop)
                            .is_some_and(|b| b.iou(rect) > 0.)
                })
                || !matched_pair
                    && !page.regions.iter().any(|r| {
                        r.kind == Kind::Label
                            && !protected(r)
                            && navigation_name(&r.text)
                            && r.confidence.unwrap_or(0.) >= 0.85
                            && r.rect
                                .clipped_local(page.crop)
                                .is_some_and(|b| buttons[1].contains_center(b))
                    })
            {
                continue;
            }
        } else if (rect.x < 0.70 || rect.y > 0.30) && !named_pair {
            continue;
        }
        // An explicit command or status reading is stronger evidence than
        // geometry. The raster fallback may recover missing navigation text;
        // it must never reinterpret a recognized process command as chrome.
        if page.regions.iter().any(|r| {
            r.uid != region.uid
                && matches!(r.kind, Kind::Label | Kind::Status)
                && r.rect
                    .clipped_local(page.crop)
                    .is_some_and(|rect| buttons.iter().any(|button| button.iou(rect) > 0.))
                && !navigation_name(&r.text)
                && !((matched_pair || named_pair)
                    && r.rect.clipped_local(page.crop).is_some_and(|v| {
                        row_shadow(region, buttons, page, r, v, (size.0 as u32, size.1 as u32))
                    }))
                && !(matched_pair
                    && r.kind == Kind::Label
                    && (r.confidence.unwrap_or(0.) >= 0.9
                        || text == "CTRL:"
                            && r.text == "FP"
                            && r.confidence.unwrap_or_default() >= 0.85)
                    && r.text.len() == 2
                    && r.text.chars().all(|c| c.is_ascii_uppercase())
                    && !command_name(&r.text)
                    && r.rect
                        .clipped_local(page.crop)
                        .is_some_and(|v| buttons[0].contains_center(v)))
        }) {
            continue;
        }
        let top = prefix.1.min(frames[0].1).min(frames[1].1);
        let bottom = prefix.3.max(frames[0].3).max(frames[1].3);
        let bounds = normalized((prefix.0, top, frames[1].2, bottom), size);
        if page.regions.iter().any(|r| {
            protected(r)
                && r.rect
                    .clipped_local(page.crop)
                    .is_some_and(|r| r.iou(bounds) > 0.)
        }) {
            continue;
        }
        result.push(SelectorRow {
            prefix_index: index,
            caption: normalized((prefix.0, top, frames[0].0, bottom), size),
            buttons,
            bounds,
        });
    }
    result
}

pub(crate) fn navigation_name(text: &str) -> bool {
    let text = text.trim().to_ascii_uppercase();
    (3..=4).contains(&text.len())
        && text.chars().all(|c| c.is_ascii_uppercase())
        && !command_name(&text)
        && !crate::safety::override_badge(&text)
        && crate::safety::semantic_kind(&text).is_none()
        && !matches!(text.as_str(), "SIS" | "BAD" | UCP | LCP)
}

pub(super) fn command_name(text: &str) -> bool {
    matches!(
        text.trim().to_ascii_uppercase().as_str(),
        "AUTO"
            | "MANUAL"
            | "HAND"
            | "MAN"
            | "OPEN"
            | "CLOSE"
            | "SHUT"
            | "STOP"
            | "START"
            | "RUN"
            | "ON"
            | "OFF"
            | "RESET"
            | "NORMAL"
            | "TRIP"
            | "DTY"
            | "SBY"
    )
}

fn frames_after(
    img: &RgbImage,
    prefix: Bounds,
    canvas: [u8; 3],
    compound: bool,
) -> Option<[Bounds; 2]> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let glyph = prefix.3.saturating_sub(prefix.1);
    if !(5..=128).contains(&glyph) {
        return None;
    }
    let (left, top, right, bottom) = (
        // The final colon can be boxed a few pixels inside the first
        // selector. Search back into the caption for the real left rail.
        if compound {
            prefix.0
        } else {
            prefix.2.saturating_sub(glyph / 2)
        },
        prefix.1.saturating_sub(glyph / 2),
        (prefix.2 + glyph * 16).min(w),
        (prefix.3 + glyph / 2).min(h),
    );
    let (ww, hh) = (right.saturating_sub(left), bottom.saturating_sub(top));
    let count = ww.checked_mul(hh)?;
    if ww < glyph * 2 || count > 256_000 || count == 0 {
        return None;
    }
    let ink = |x: usize, y: usize| {
        img.get_pixel(x as u32, y as u32)
            .0
            .iter()
            .zip(canvas)
            .any(|(a, b)| a.abs_diff(b) >= 10)
    };
    let mut visited = vec![0u64; count.div_ceil(64)];
    let mut queue = VecDeque::new();
    let mut frames = Vec::new();
    for seed in 0..count {
        if visited[seed / 64] & (1 << (seed % 64)) != 0 || !ink(left + seed % ww, top + seed / ww) {
            continue;
        }
        visited[seed / 64] |= 1 << (seed % 64);
        queue.push_back(seed);
        let (mut a, mut b, mut c, mut d) = (ww, hh, 0usize, 0usize);
        while let Some(index) = queue.pop_front() {
            let (x, y) = (index % ww, index / ww);
            a = a.min(x);
            b = b.min(y);
            c = c.max(x);
            d = d.max(y);
            for ny in y.saturating_sub(1)..=(y + 1).min(hh - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(ww - 1) {
                    let next = ny * ww + nx;
                    if visited[next / 64] & (1 << (next % 64)) == 0 && ink(left + nx, top + ny) {
                        visited[next / 64] |= 1 << (next % 64);
                        queue.push_back(next);
                    }
                }
            }
        }
        let (bw, bh) = (c - a + 1, d - b + 1);
        if a == 0
            || b == 0
            || c + 1 >= ww
            || d + 1 >= hh
            || bh < (glyph / 2).max(5)
            || bh > glyph * 2
            || bw < glyph.max(bh)
            || bw > glyph * 8
        {
            continue;
        }
        let (a, b, c, d) = (left + a, top + b, left + c + 1, top + d + 1);
        let horizontal = [b, d - 2]
            .into_iter()
            .all(|y| (a..c).filter(|&x| ink(x, y) || ink(x, y + 1)).count() * 100 >= bw * 80);
        let vertical = [a, c - 2]
            .into_iter()
            .all(|x| (b..d).filter(|&y| ink(x, y) || ink(x + 1, y)).count() * 100 >= bh * 80);
        if horizontal && vertical {
            frames.push((a, b, c, d));
        }
    }
    frames.sort_unstable();
    for (i, &a) in frames.iter().enumerate() {
        for &b in &frames[i + 1..] {
            if !compound && prefix.2.saturating_sub(a.0) > glyph / 3
                || a.0.saturating_sub(prefix.2) > glyph * 3
                || b.0 < a.2
                || b.0 - a.2 > glyph
                || a.1.abs_diff(b.1) > glyph / 3 + 1
                || a.3.abs_diff(b.3) > glyph / 3 + 1
                || (a.1 + a.3).abs_diff(prefix.1 + prefix.3) > glyph
            {
                continue;
            }
            let dark_surface = |(x0, y0, x1, y1): Bounds| {
                let limit = luma(canvas).saturating_sub(24);
                let mut dark = 0usize;
                let mut total = 0usize;
                for y in y0 + 2..y1 - 2 {
                    for x in x0 + 2..x1 - 2 {
                        let pixel = img.get_pixel(x as u32, y as u32).0;
                        dark += usize::from(sat(pixel) <= 24 && luma(pixel) <= limit);
                        total += 1;
                    }
                }
                dark * 100 >= total.max(1) * 40
            };
            if dark_surface(a) || dark_surface(b) {
                return Some([a, b]);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Region, ReviewChoice, Source};

    #[test]
    #[ignore = "Private native source stages and automatic inventory; no OCR references"]
    fn private_native_station_replay() {
        let root = std::path::PathBuf::from(std::env::var_os("HMI_STATION_REPLAY_ROOT").unwrap());
        let output =
            std::path::PathBuf::from(std::env::var_os("HMI_STATION_REPLAY_REPORT").unwrap());
        let selected = std::env::var("HMI_STATION_REPLAY_CASES").unwrap();
        assert!(!output.exists());
        std::fs::create_dir_all(output.parent().unwrap()).unwrap();
        let mut report = Vec::new();
        let mut failed = false;
        for name in selected.split(',') {
            let folder = root.join(name);
            let q: serde_json::Value =
                serde_json::from_slice(&std::fs::read(folder.join("quality.json")).unwrap())
                    .unwrap();
            let size = (
                q["source_dimensions"][0].as_f64().unwrap() as f32,
                q["source_dimensions"][1].as_f64().unwrap() as f32,
            );
            let g = &q["geometry"]["crop"];
            let mut page = Page::new(0, name.into(), Source::Image("unused.png".into()));
            page.regions = serde_json::from_value(q["regions"].clone()).unwrap();
            page.crop = BoxN {
                x: g[0].as_f64().unwrap() as f32 / size.0,
                y: g[1].as_f64().unwrap() as f32 / size.1,
                w: g[2].as_f64().unwrap() as f32 / size.0,
                h: g[3].as_f64().unwrap() as f32 / size.1,
            };
            let source = image::open(folder.join("stage-area-filter.png"))
                .unwrap()
                .into_rgb8();
            let before = evidence(&source, &page, &[], &[]);
            let mut after = source.clone();
            clean_experion_top_right_controls(&mut after, &page, &[]);
            let remaining = evidence(&after, &page, &[], &[]);
            let mut checked = 0;
            for r in page.regions.iter().filter(|r| {
                matches!(r.kind, Kind::Tag | Kind::Unit | Kind::Protect)
                    || r.manual
                    || r.review_choice == Some(ReviewChoice::Keep)
                    || r.text.contains("MODULE")
            }) {
                let Some(rect) = r.rect.clipped_local(page.crop) else {
                    continue;
                };
                let (a, b, c, d) = rect.to_pixel_rect(source.width(), source.height());
                for y in b..d {
                    for x in a..c {
                        assert_eq!(
                            source.get_pixel(x, y),
                            after.get_pixel(x, y),
                            "{name} preserved{}at{x},{y}",
                            r.text
                        );
                        checked += 1;
                    }
                }
            }
            let changed = source
                .pixels()
                .zip(after.pixels())
                .filter(|(a, b)| a != b)
                .count();
            failed |= before.is_empty() || !remaining.is_empty() || changed == 0;
            after
                .save(output.parent().unwrap().join(format!("{name}.png")))
                .unwrap();
            report.push(serde_json::json!({"case":name,"before":before.len(),"after":remaining.len(),"remaining":remaining.iter().map(|(i,r,n)|serde_json::json!({"uid":page.regions[*i].uid,"rect":r,"pixels":n})).collect::<Vec<_>>(),"changed":changed,"protected_pixels_checked":checked}));
        }
        std::fs::write(output, serde_json::to_vec_pretty(&report).unwrap()).unwrap();
        assert!(!failed, "native station residuals remain");
    }

    fn label(text: &str, [x, y, w, h]: [u32; 4], size: (u32, u32)) -> Region {
        Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Label,
            text: text.into(),
            rect: BoxN {
                x: x as f32 / size.0 as f32,
                y: y as f32 / size.1 as f32,
                w: w as f32 / size.0 as f32,
                h: h as f32 / size.1 as f32,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        }
    }

    #[test]
    fn module_overhang_requires_a_proved_prefix_clear_gap_and_crossing_ink() {
        let bg = [192; 3];
        let mut img = RgbImage::from_pixel(260, 80, Rgb(bg));
        let bounds = (20, 20, 130, 40);
        let module = label("MODULE 5P", [20, 20, 110, 20], img.dimensions());
        let prefix = [(120, 19, 200, 42)];
        for y in 23..37 {
            img.put_pixel(110, y, Rgb([90; 3]));
            for x in 127..133 {
                img.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        let guard = |img: &RgbImage, r: &Region, p: &[_]| module_guard(img, r, bounds, p, bg);
        assert_eq!(guard(&img, &module, &prefix), (20, 20, 119, 40));
        assert_eq!(guard(&img, &module, &[]), bounds);
        let mut keep = module.clone();
        keep.review_choice = Some(ReviewChoice::Keep);
        assert_eq!(guard(&img, &keep, &prefix), bounds);
        keep = module.clone();
        keep.manual = true;
        assert_eq!(guard(&img, &keep, &prefix), bounds);
        keep = module.clone();
        keep.kind = Kind::Tag;
        assert_eq!(guard(&img, &keep, &prefix), bounds);
        img.put_pixel(120, 26, Rgb([155; 3]));
        assert_eq!(guard(&img, &module, &prefix), bounds);
        img.put_pixel(120, 26, Rgb(bg));
        for y in 23..37 {
            img.put_pixel(131, y, Rgb(bg));
        }
        assert_eq!(guard(&img, &module, &prefix), bounds);
    }

    fn fixture(factor: u32) -> (RgbImage, Page) {
        let size = (1000 * factor, 500 * factor);
        let mut image = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
        for y in 100 * factor..495 * factor {
            for x in 20 * factor..980 * factor {
                image.put_pixel(x, y, Rgb([210; 3]));
            }
        }
        for a in [820, 900] {
            for y in 60 * factor..86 * factor {
                for x in a * factor..(a + 70) * factor {
                    image.put_pixel(
                        x,
                        y,
                        Rgb([if x < (a + 1) * factor
                            || x >= (a + 69) * factor
                            || y < 61 * factor
                            || y >= 85 * factor
                        {
                            60
                        } else {
                            128
                        }; 3]),
                    );
                }
            }
        }
        for (a, b, c, d, value) in [
            (775, 66, 795, 78, 30),
            (815, 67, 817, 69, 30),
            (815, 76, 817, 78, 30),
            (850, 95, 930, 103, 140),
            (735, 116, 810, 123, 40),
            (930, 116, 960, 123, 40),
            (720, 145, 980, 146, 30),
        ] {
            for y in b * factor..d * factor {
                for x in a * factor..c * factor {
                    image.put_pixel(x, y, Rgb([value; 3]));
                }
            }
        }
        let mut page = Page::new(
            0,
            "missed selector text".into(),
            Source::Image("unused".into()),
        );
        let region = |text, rect: [u32; 4]| label(text, rect.map(|v| v * factor), size);
        page.regions = vec![
            region("CTRL", [768, 64, 44, 18]),
            region("MODULE 1", [845, 92, 100, 15]),
            region("PI-1234-01", [730, 112, 90, 20]),
            region("Barg", [925, 112, 50, 20]),
        ];
        page.regions[2].kind = Kind::Tag;
        page.regions[3].kind = Kind::Unit;
        (image, page)
    }

    #[test]
    fn final_qa_checks_the_surviving_button_after_the_other_controls_disappear() {
        let (mut source, mut page) = fixture(1);
        let size = source.dimensions();
        page.regions[0] = label("CTRL :", [768, 64, 50, 18], size);
        page.regions.push(label("SITE", [820, 64, 64, 18], size));
        page.regions.push(label("LAB", [906, 64, 56, 18], size));
        for x in 830..870 {
            for y in 68..77 {
                source.put_pixel(x, y, Rgb([225; 3]));
            }
        }
        let candidates = station_control_candidates(&source, &page, &[]);
        let ids: Vec<_> = candidates
            .iter()
            .map(|(i, _)| page.regions[*i].uid)
            .collect();
        let mut clean = source.clone();
        apply_station_candidates(&mut clean, &page, &candidates);
        let geometry =
            crate::image_geometry::ImageGeometry::new(size, (0, 0, size.0, size.1), 0., size);
        let check = |image: &RgbImage, p: &Page, source_ids: &[u64]| {
            run_qa_gate_for_settings(
                image,
                p,
                &geometry,
                0,
                &Settings::default(),
                None,
                source_ids,
            )
        };
        assert!(check(&clean, &page, &ids).passed);
        for x in 823..890 {
            for y in 64..82 {
                clean.put_pixel(x, y, *source.get_pixel(x, y));
            }
        }
        let failed = check(&clean, &page, &ids);
        assert!(!failed.passed && failed.experion_chrome_detected);
        assert_eq!(failed.review_regions, vec![4]);
        assert_eq!(failed.pixel_findings.len(), 1);
        assert!(check(&clean, &page, &[]).passed);
        page.regions[4].review_choice = Some(ReviewChoice::Keep);
        assert!(check(&clean, &page, &ids).passed);
    }

    #[test]
    fn duplicate_button_reading_across_the_bevel_does_not_protect_the_selector() {
        for factor in [1, 2] {
            let (mut source, mut page) = fixture(factor);
            let size = source.dimensions();
            let reading = |text, rect: [u32; 4]| label(text, rect.map(|v| v * factor), size);
            page.regions[0] = reading("CTRL :", [768, 64, 50, 18]);
            page.regions.push(reading("SITE", [820, 64, 64, 18]));
            page.regions.push(reading("LAB", [906, 64, 56, 18]));
            page.regions.push(reading("SITE", [823, 64, 73, 18]));
            for x in 830 * factor..870 * factor {
                for y in 68 * factor..77 * factor {
                    source.put_pixel(x, y, Rgb([225; 3]));
                }
            }
            for reverse in [false, true] {
                let mut test = page.clone();
                if reverse {
                    test.regions.reverse();
                }
                let candidates = station_control_candidates(&source, &test, &[]);
                assert_eq!(
                    candidates
                        .iter()
                        .filter(|(i, _)| test.regions[*i].text == "SITE")
                        .count(),
                    2
                );
                let mut clean = source.clone();
                apply_station_candidates(&mut clean, &test, &candidates);
                for (x, y, pixel) in source.enumerate_pixels() {
                    let row = (768 * factor..970 * factor).contains(&x)
                        && (60 * factor..86 * factor).contains(&y);
                    assert_eq!(
                        clean.get_pixel(x, y).0,
                        if row { [192; 3] } else { pixel.0 },
                        "{x},{y}"
                    );
                }
            }
            for variant in 0..9 {
                let mut guarded = page.clone();
                let r = &mut guarded.regions[6];
                match variant {
                    0 => r.manual = true,
                    1 => r.review_choice = Some(ReviewChoice::Keep),
                    2 => r.kind = Kind::Tag,
                    3 => r.kind = Kind::Unit,
                    4 => r.kind = Kind::Protect,
                    5 => r.text = "STOP".into(),
                    6 => r.text = "BASE".into(),
                    7 => r.confidence = Some(0.60),
                    _ => r.rect.x += 0.028,
                }
                let candidates = station_control_candidates(&source, &guarded, &[]);
                assert!(!candidates.iter().any(|(i, _)| *i == 6), "guard {variant}");
                let mut clean = source.clone();
                apply_station_candidates(&mut clean, &guarded, &candidates);
                let x = 865 * factor;
                let y = 70 * factor;
                assert_eq!(
                    clean.get_pixel(x, y),
                    source.get_pixel(x, y),
                    "guard {variant}"
                );
            }
        }
    }

    #[test]
    fn first_button_ocr_can_overlap_the_colon_of_a_proved_selector() {
        let (source, mut page) = fixture(1);
        let size = source.dimensions();
        page.regions[0] = label("CTRL :", [768, 64, 54, 18], size);
        page.regions[0].confidence = Some(0.94);
        page.regions.push(label("SITE", [814, 64, 64, 18], size));
        page.regions.push(label("LAB", [910, 64, 50, 18], size));
        let proved = rows(&source, &page);
        assert_eq!(proved.len(), 1);
        let row = &proved[0];
        let owns = |r: &Region| row.owns_label(&page.regions[0], r, r.rect, size);
        assert!(owns(&page.regions[4]));
        let mut cleaned = source.clone();
        clean_experion_top_right_controls(&mut cleaned, &page, &[]);
        for (x, y, original) in source.enumerate_pixels() {
            if (768..970).contains(&x) && (60..86).contains(&y) {
                assert_eq!(cleaned.get_pixel(x, y).0, [192; 3]);
            } else {
                assert_eq!(cleaned.get_pixel(x, y), original);
            }
        }
        for variant in 0..7 {
            let mut other = page.regions[4].clone();
            match variant {
                0 => other.kind = Kind::Tag,
                1 => other.kind = Kind::Unit,
                2 => other.manual = true,
                3 => other.review_choice = Some(ReviewChoice::Keep),
                4 => other.rect.x -= 0.02,
                5 => other.text = "STOP".into(),
                _ => other.confidence = Some(0.75),
            }
            assert!(!owns(&other));
        }
    }

    #[test]
    fn overhanging_ctrl_colon_does_not_clip_a_matched_pair_or_an_adjacent_panel() {
        let (mut source, mut page) = fixture(1);
        page.regions[0] = label("CTRL :", [768, 64, 56, 18], source.dimensions());
        page.regions
            .push(label("FP", [826, 66, 23, 14], source.dimensions()));
        page.regions[4].confidence = Some(0.89);
        for l in [820, 900] {
            for x in l + 13..l + 56 {
                for y in 66..80 {
                    source.put_pixel(x, y, Rgb([248; 3]));
                }
            }
        }
        for y in 62..100 {
            source.put_pixel(763, y, Rgb([0; 3]));
        }
        assert_eq!(rows(&source, &page).len(), 1);
        let mut protected = page.clone();
        protected.regions[4].manual = true;
        assert!(rows(&source, &protected).is_empty());
        clean_experion_top_right_controls(&mut source, &page, &[]);
        assert_eq!(source.get_pixel(763, 68).0, [0; 3]);
        assert_eq!(source.get_pixel(869, 74).0, [192; 3]);
        assert_eq!(source.get_pixel(930, 74).0, [192; 3]);
    }

    #[test]
    fn named_station_selector_is_removed_at_mid_height_without_a_position_rule() {
        let (mut source, mut page) = fixture(1);
        let row = image::imageops::crop_imm(&source, 768, 60, 202, 26).to_image();
        for y in 60..86 {
            for x in 768..970 {
                source.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        for y in 200..340 {
            for x in 20..400 {
                source.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        image::imageops::replace(&mut source, &row, 88, 260);
        page.regions[0].rect.x -= 0.68;
        page.regions[0].rect.y += 0.4;
        assert!(
            rows(&source, &page).is_empty(),
            "Missing names cannot extend the raster fallback beyond top-right"
        );
        page.regions
            .push(label("SITE", [145, 264, 45, 18], source.dimensions()));
        page.regions
            .push(label("ROOM", [225, 264, 45, 18], source.dimensions()));
        let proved = rows(&source, &page);
        assert_eq!(proved.len(), 1);
        let mut output = source.clone();
        clean_experion_top_right_controls(&mut output, &page, &[]);
        let (a, b, c, d) = proved[0].bounds.to_pixel_rect(1000, 500);
        for (x, y, pixel) in source.enumerate_pixels() {
            assert_eq!(
                output.get_pixel(x, y).0,
                if (a..c).contains(&x) && (b..d).contains(&y) {
                    [192; 3]
                } else {
                    pixel.0
                },
                "Only the proved selector row may change at {x},{y}"
            );
        }
        page.regions.last_mut().unwrap().text = "STOP".into();
        assert!(
            rows(&source, &page).is_empty(),
            "Process commands must survive"
        );
        page.regions.last_mut().unwrap().text = "ROOM".into();
        page.regions.last_mut().unwrap().review_choice = Some(ReviewChoice::Keep);
        assert!(
            rows(&source, &page).is_empty(),
            "Explicit protection takes precedence"
        );
    }

    #[test]
    fn missed_button_ocr_uses_two_physical_frames_and_keeps_every_neighbor_pixel() {
        for factor in [1, 2] {
            let (source, page) = fixture(factor);
            let proved = rows(&source, &page);
            assert_eq!(proved.len(), 1);
            let before = run_qa_gate_for_settings(
                &source,
                &page,
                &crate::image_geometry::ImageGeometry::new(
                    source.dimensions(),
                    (0, 0, source.width(), source.height()),
                    0.,
                    source.dimensions(),
                ),
                0,
                &Settings::default(),
                None,
                &[],
            );
            assert!(!before.passed);
            assert_eq!(before.review_regions, vec![0]);
            assert!(before
                .findings
                .iter()
                .any(|r| r.region_uid == Some(page.regions[0].uid)));
            assert_eq!(before.pixel_findings.len(), 1);
            let mut cleaned = source.clone();
            clean_experion_top_right_controls(&mut cleaned, &page, &[]);
            for (x, y, original) in source.enumerate_pixels() {
                let (local_x, local_y) = (x / factor, y / factor);
                let control = ((768..820).contains(&local_x)
                    || (820..890).contains(&local_x)
                    || (900..970).contains(&local_x))
                    && (60..86).contains(&local_y);
                assert_eq!(
                    cleaned.get_pixel(x, y).0,
                    if control { [192; 3] } else { original.0 },
                    "selector native pixel {x},{y}"
                );
            }
            let after = run_qa_gate_for_settings(
                &cleaned,
                &page,
                &crate::image_geometry::ImageGeometry::new(
                    source.dimensions(),
                    (0, 0, source.width(), source.height()),
                    0.,
                    source.dimensions(),
                ),
                0,
                &Settings::default(),
                None,
                &[],
            );
            assert!(after.passed, "{:?}", after.reasons);
            assert!(after.pixel_findings.is_empty());
        }
    }

    #[test]
    fn scan_colon_dot_misread_as_i_needs_the_right_edge_of_a_proven_caption() {
        let (mut source, mut page) = fixture(1);
        page.regions[0] = label("CTRL :", [768, 64, 50, 18], source.dimensions());
        page.regions
            .push(label("I", [812, 69, 5, 5], source.dimensions()));
        for y in 69..74 {
            for x in 812..817 {
                source.put_pixel(x, y, Rgb([30; 3]));
            }
        }
        let candidate = |p: &Page| {
            station_control_candidates(&source, p, &[])
                .iter()
                .any(|&(i, _)| i == 4)
        };
        assert!(candidate(&page));
        page.regions[4].manual = true;
        assert!(!candidate(&page));
        page.regions[4] = label("I", [779, 69, 5, 5], source.dimensions());
        assert!(!candidate(&page));
    }

    #[test]
    fn proved_station_caption_and_button_shadows_join_the_same_removal_group() {
        for (text, rect, confidence) in [
            ("CTRL1:", [769, 65, 51, 16], 0.92),
            ("CTRL1", [769, 65, 57, 16], 0.93),
            ("7LL", [782, 70, 17, 6], 0.32),
            ("F", [821, 65, 20, 16], 0.94),
        ] {
            let (source, mut page) = fixture(1);
            page.regions[0] = label("CTRL :", [768, 64, 50, 18], source.dimensions());
            page.regions
                .push(label("FARM", [827, 64, 58, 18], source.dimensions()));
            page.regions
                .push(label("LAB", [906, 64, 56, 18], source.dimensions()));
            let mut shadow = label(text, rect, source.dimensions());
            shadow.confidence = Some(confidence);
            let index = page.regions.len();
            page.regions.push(shadow);
            let candidates = station_control_candidates(&source, &page, &[]);
            assert!(candidates.iter().any(|&(i, _)| i == index), "{text}");
            let mut clean = source.clone();
            clean_experion_top_right_controls(&mut clean, &page, &[]);
            for (x, y, pixel) in source.enumerate_pixels() {
                let control =
                    ((768..890).contains(&x) || (900..970).contains(&x)) && (60..86).contains(&y);
                assert_eq!(
                    clean.get_pixel(x, y).0,
                    if control { [192; 3] } else { pixel.0 },
                    "{text} at{x},{y}"
                );
            }
            for variant in 0..6 {
                let mut guarded = page.clone();
                match variant {
                    0 => guarded.regions[index].manual = true,
                    1 => guarded.regions[index].review_choice = Some(ReviewChoice::Keep),
                    2 => guarded.regions[index].kind = Kind::Unit,
                    3 => guarded.regions[index].kind = Kind::Tag,
                    4 => guarded.regions[index].kind = Kind::Status,
                    _ => guarded.regions[index].text = "RUN".into(),
                }
                assert!(
                    !station_control_candidates(&source, &guarded, &[])
                        .iter()
                        .any(|&(i, _)| i == index),
                    "guard{variant}/{text}"
                );
                let mut clean = source.clone();
                clean_experion_top_right_controls(&mut clean, &guarded, &[]);
                let (a, b, c, d) = guarded.regions[index]
                    .rect
                    .to_pixel_rect(source.width(), source.height());
                for y in b..d {
                    for x in a..c {
                        assert_eq!(
                            clean.get_pixel(x, y),
                            source.get_pixel(x, y),
                            "guard{variant}/{text}at{x},{y}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn a_weak_numeric_colon_dot_can_include_a_bounded_antialiasing_halo() {
        let (source, mut page) = fixture(2);
        page.regions[0] = label("CTRL :", [1536, 128, 100, 36], source.dimensions());
        let mut dot = label("1", [1628, 134, 10, 10], source.dimensions());
        dot.kind = Kind::Value;
        dot.independently_confirmed = false;
        dot.confidence = Some(0.4);
        page.regions.push(dot);
        assert!(station_control_candidates(&source, &page, &[])
            .iter()
            .any(|&(i, _)| i == 4));
        for variant in 0..3 {
            let mut guarded = page.clone();
            match variant {
                0 => guarded.regions[4].review_choice = Some(ReviewChoice::Keep),
                1 => guarded.regions[4].independently_confirmed = true,
                _ => guarded.regions[4].rect.x += 20. / source.width() as f32,
            }
            assert!(
                !station_control_candidates(&source, &guarded, &[])
                    .iter()
                    .any(|&(i, _)| i == 4),
                "guard{variant}"
            );
        }
    }

    #[test]
    fn a_square_ocr_shadow_of_a_proved_ctrl_colon_clears_without_releasing_other_symbols() {
        let (mut source, mut page) = fixture(1);
        page.regions[0] = label("CTRL :", [768, 64, 50, 18], source.dimensions());
        page.regions
            .push(label("■", [814, 75, 4, 4], source.dimensions()));
        for y in 75..79 {
            for x in 814..818 {
                source.put_pixel(x, y, Rgb([30; 3]));
            }
        }
        let candidates = station_control_candidates(&source, &page, &[]);
        assert_eq!(
            candidates.iter().map(|(i, _)| *i).collect::<Vec<_>>(),
            vec![0, 4]
        );
        let mut clean = source.clone();
        clean_experion_top_right_controls(&mut clean, &page, &[]);
        for (x, y, original) in source.enumerate_pixels() {
            let control =
                ((768..890).contains(&x) || (900..970).contains(&x)) && (60..86).contains(&y);
            assert_eq!(
                clean.get_pixel(x, y).0,
                if control { [192; 3] } else { original.0 },
                "station colon shadow native pixel {x},{y}"
            );
        }
        let geometry = crate::image_geometry::ImageGeometry::new(
            source.dimensions(),
            (0, 0, source.width(), source.height()),
            0.,
            source.dimensions(),
        );
        let passed =
            run_qa_gate_for_settings(&clean, &page, &geometry, 0, &Settings::default(), None, &[]);
        assert!(passed.passed, "{:?}", passed.reasons);
        // Keep the final-pixel gate strict: the small black point alone must
        // still block if a future cleanup leaves it inside the recorded caption.
        let mut residual = clean.clone();
        for y in 75..79 {
            for x in 814..818 {
                residual.put_pixel(x, y, Rgb([30; 3]));
            }
        }
        let failed = run_qa_gate_for_settings(
            &residual,
            &page,
            &geometry,
            0,
            &Settings::default(),
            None,
            &[],
        );
        assert!(!failed.passed);
        assert!(failed
            .reasons
            .iter()
            .any(|r| r == "controles da estação ainda detectados"));
        assert!(failed
            .findings
            .iter()
            .any(|r| r.region_uid == Some(page.regions[0].uid)));

        let shadow_is_not_a_candidate = |image: &RgbImage, page: &Page| {
            assert!(!station_control_candidates(image, page, &[])
                .iter()
                .any(|(i, _)| *i == 4));
        };
        for kind in [
            Kind::Tag,
            Kind::Unit,
            Kind::Protect,
            Kind::Interlock,
            Kind::Alarm,
            Kind::Status,
            Kind::Value,
        ] {
            let mut protected = page.clone();
            protected.regions[4].kind = kind;
            shadow_is_not_a_candidate(&source, &protected);
        }
        for (manual, choice) in [
            (true, None),
            (true, Some(ReviewChoice::Remove)),
            (false, Some(ReviewChoice::Keep)),
        ] {
            let mut protected = page.clone();
            protected.regions[4].manual = manual;
            protected.regions[4].review_choice = choice;
            protected.regions[4].remove = choice == Some(ReviewChoice::Remove);
            shadow_is_not_a_candidate(&source, &protected);
        }
        for text in ["CTRL", "CTRL:MAIN", "PROCESS:"] {
            let mut other = page.clone();
            other.regions[0].text = text.into();
            shadow_is_not_a_candidate(&source, &other);
        }
        for text in ["SIS", "PSD", "0", "A", "!"] {
            let mut other = page.clone();
            other.regions[4].text = text.into();
            shadow_is_not_a_candidate(&source, &other);
        }
        for rect in [
            [760, 75, 4, 4],
            [819, 75, 4, 4],
            [814, 84, 4, 4],
            [795, 65, 18, 15],
        ] {
            let mut outside = page.clone();
            outside.regions[4] = label("■", rect, source.dimensions());
            shadow_is_not_a_candidate(&source, &outside);
        }
        let mut one_frame = source.clone();
        for y in 60..86 {
            for x in 900..970 {
                one_frame.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        shadow_is_not_a_candidate(&one_frame, &page);
    }

    #[test]
    fn missing_text_geometry_never_overrides_units_safety_manual_choices_or_a_single_frame() {
        let (source, page) = fixture(1);
        for kind in [
            Kind::Tag,
            Kind::Unit,
            Kind::Protect,
            Kind::Interlock,
            Kind::Alarm,
        ] {
            let mut protected = page.clone();
            let mut region = label("STATIC", [835, 64, 30, 18], source.dimensions());
            region.kind = kind;
            protected.regions.push(region);
            assert!(rows(&source, &protected).is_empty());
            let mut result = source.clone();
            clean_experion_top_right_controls(&mut result, &protected, &[]);
            assert_eq!(result, source);
        }
        for text in ["ESD", "PSD", "HIPPS", "SIS", "MOS", "UCP", "LCP"] {
            let mut protected = page.clone();
            protected
                .regions
                .push(label(text, [915, 64, 30, 18], source.dimensions()));
            assert!(rows(&source, &protected).is_empty(), "{text}");
        }
        for choice in [ReviewChoice::Keep, ReviewChoice::Remove] {
            let mut protected = page.clone();
            let mut region = label("BUTTON", [835, 64, 30, 18], source.dimensions());
            region.choose(choice);
            protected.regions.push(region);
            assert!(rows(&source, &protected).is_empty());
        }
        let mut absent = page.clone();
        absent.regions[0].text = "PROCESS".into();
        assert!(rows(&source, &absent).is_empty());
        absent = page.clone();
        absent.regions[0].confidence = Some(0.84);
        assert!(rows(&source, &absent).is_empty());
        for rect in [[100, 64, 44, 18], [768, 200, 44, 18]] {
            absent = page.clone();
            absent.regions[0] = label("CTRL", rect, source.dimensions());
            assert!(rows(&source, &absent).is_empty());
        }
        let mut one = source.clone();
        for y in 60..86 {
            for x in 900..970 {
                one.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        assert!(rows(&one, &page).is_empty());
        let mut bright = source.clone();
        for y in 61..85 {
            for a in [820, 900] {
                for x in a + 1..a + 69 {
                    bright.put_pixel(x, y, Rgb([221; 3]));
                }
            }
        }
        assert!(
            rows(&bright, &page).is_empty(),
            "Two light data readouts are not selectors"
        );
        for kind in [Kind::Label, Kind::Status] {
            for names in [["AUTO", "MANUAL"], ["RUN", "STOP"], ["ON", "OFF"]] {
                let mut commands = page.clone();
                for (text, x) in names.into_iter().zip([825, 905]) {
                    let mut command = label(text, [x, 64, 60, 18], source.dimensions());
                    command.kind = kind;
                    commands.regions.push(command);
                }
                assert!(rows(&source, &commands).is_empty());
                let mut image = source.clone();
                clean_experion_top_right_controls(&mut image, &commands, &[]);
                assert_eq!(image, source, "Explicit commands are not station chrome");
            }
        }
    }

    #[test]
    fn unrelated_compounds_do_not_disable_a_separate_source_proved_selector() {
        let (source, page) = fixture(1);
        for (text, rect) in [
            ("CTRL:MAIN", [100, 200, 120, 18]),
            ("CTRL:ESD", [100, 200, 120, 18]),
        ] {
            let mut unrelated = page.clone();
            let mut compound = label(text, rect, source.dimensions());
            compound.manual = true;
            compound.review_choice = Some(ReviewChoice::Keep);
            unrelated.regions.push(compound);
            assert_eq!(rows(&source, &unrelated).len(), 1);
        }
        let mut cropped = page.clone();
        cropped.crop = BoxN {
            x: 0.1,
            y: 0.1,
            w: 0.8,
            h: 0.8,
        };
        for region in &mut cropped.regions {
            region.rect = region.rect.global(cropped.crop);
        }
        cropped
            .regions
            .push(label("CTRL:MAIN", [10, 10, 60, 18], source.dimensions()));
        assert_eq!(rows(&source, &cropped).len(), 1);
        let mut overlapping = page;
        overlapping
            .regions
            .push(label("CTRL:MAIN", [768, 64, 120, 18], source.dimensions()));
        assert!(
            rows(&source, &overlapping).is_empty(),
            "Use concordant OCR proof for this occurrence"
        );
    }
}

//! Resolve short automatic proposals only when a separate part of the drawing
//! identifies their role. These checks run before any user decisions are merged.
use super::*;
use crate::model::ReviewChoice;

pub(super) mod controls;

pub(crate) type Bounds = (u32, u32, u32, u32);

/// Recover the four straight sides even when a pipe touches the outside.
/// The central strokes of a letter cannot serve as sides. Search from outside
/// in, require the same ink on all four sides and reject broken sides.
pub(crate) fn enclosure(rgb: &RgbImage, rect: BoxN, ink: u8, wide: bool) -> Option<Bounds> {
    let (w, h) = rgb.dimensions();
    let (x, y, r, b) = rect.to_pixel_rect(w, h);
    let g = b - y;
    if !(16..=112).contains(&g) || !(g / 2..=5 * g).contains(&(r - x)) {
        return None;
    }
    let on = |i, j| rgb.get_pixel(i, j).0 == [ink; 3];
    let (cx, cy) = ((x + r) / 2, (y + b) / 2);
    let a = if wide && ink != 0 {
        (r - x) / 2 + g / 3
    } else if wide {
        g * 11 / 4
    } else {
        g
    };
    let range = ((r - x) / 3).max(g / 3);
    if cx < range {
        return None;
    }
    let column = |&i: &u32| (cy - g / 4..=cy + g / 4).all(|j| on(i, j));
    let l = (cx.saturating_sub(a)..=cx - range).find(column)?;
    let u = (cx + range..(cx + a + 1).min(w)).rev().find(column)?;
    let line = |&j: &u32| (l..=u).all(|i| on(i, j));
    let pad = if wide { g * 3 / 2 } else { g };
    let t = (cy.saturating_sub(pad)..=cy - g / 3)
        .find(|&j| line(&j) && (j..cy).all(|q| on(l, q) && on(u, q)))?;
    let d = (cy + g / 3..(cy + pad + 1).min(h))
        .rev()
        .find(|&j| line(&j) && (cy..j).all(|q| on(l, q) && on(u, q)))?;
    if (t..=d).all(|j| on(l, j) && on(u, j))
        && l > 0
        && t > 0
        && u + 1 < w
        && d + 1 < h
        && (l + u).abs_diff(cx * 2) <= g / 2
        && (t + d).abs_diff(cy * 2) <= g / 2
    {
        Some((l, t, u + 1, d + 1))
    } else {
        None
    }
}

fn symbol(rgb: &RgbImage, b: BoxN, alongside: bool, vessel: bool, dashed_feed: bool) -> bool {
    let Some((l, t, r, d)) = enclosure(rgb, b, if alongside { 105 } else { 0 }, vessel) else {
        return false;
    };
    let (w, h) = (r - l, d - t);
    let gap = h / 8;
    if gap < 2
        || if vessel {
            w < 2 * h || w > 3 * h
        } else {
            w * 5 < 4 * h || w * 4 > 5 * h
        }
    {
        return false;
    }
    let fill = if alongside { 192 } else { 210 };
    let neutral = |x, y| rgb.get_pixel(x, y).0 == [fill; 3];
    if !(l + gap..r - gap).all(|i| neutral(i, t + gap) && neutral(i, d - gap - 1))
        || !(t + gap..d - gap).all(|j| neutral(l + gap, j) && neutral(r - gap - 1, j))
    {
        return false;
    }
    if alongside {
        return true;
    }
    let wire = |i, j| {
        rgb.get_pixel_checked(i, j)
            .is_some_and(|p| p.0 == [95; 3] || p.0 == [0; 3])
    };
    let cy = (t + d) / 2;
    if vessel {
        // The cylindrical shell has a second end cap at both ends.
        return (gap..=h / 3).any(|off| l >= off && wire(l - off, cy))
            && (gap..=h / 3).any(|off| wire(r + off - 1, cy))
            && t >= gap
            && ((l + r) / 2 - gap..=(l + r) / 2 + gap).any(|x| {
                if (0..gap).all(|i| wire(x, t - 1 - i)) {
                    return true;
                }
                // On a matched motor loop the last signal dash may
                // stop just before the casing. Only bridge plain canvas.
                dashed_feed
                    && t >= gap * 2
                    && (1..=gap / 3).any(|n| {
                        (0..n).all(|i| rgb.get_pixel(x, t - 1 - i).0 == [192; 3])
                            && (n..n + gap).all(|i| rgb.get_pixel(x, t - 1 - i).0 == [95; 3])
                    })
            });
    }
    l >= gap * 2
        && (cy - gap..=cy + gap).any(|j| (0..gap * 2).all(|i| wire(l - 1 - i, j) && wire(r + i, j)))
}

/// A relief valve's printed lift pressure is an engineering annotation.
/// Require the whole SET @ / pressure / unit row and the aligned PSV tag,
/// rather than protecting the setpoints of nearby process controllers.
fn fixed_relief_pressure(rows: &mut [Region], size: (u32, u32)) {
    let reliable = |r: &Region| {
        !r.manual
            && r.rect.valid()
            && r.confidence.unwrap_or_default() >= 0.90
            && r.review_choice != Some(ReviewChoice::Pending)
    };
    for i in 0..rows.len() {
        let caption = &rows[i];
        if caption.kind != Kind::Label || caption.text.trim() != "SET @" || !reliable(caption) {
            continue;
        }
        let c = caption.rect;
        let g = c.h * size.1 as f32 / size.0 as f32;
        let center = |r: BoxN| r.x + r.w * 0.5;
        let aligned = |r: &Region| {
            reliable(r) && ((r.rect.y - c.y) + (r.rect.h - c.h) * 0.5).abs() <= c.h * 0.25
        };
        let mut values = rows.iter().enumerate().filter(|(_, r)| {
            r.kind == Kind::Value
                && r.numeric_only
                && aligned(r)
                && numeric::is_standalone_numeric(&r.text)
                && (-0.10..0.85).contains(&((r.rect.x - c.x - c.w) / g))
        });
        let Some((index, value)) = values.next() else {
            continue;
        };
        if values.next().is_some() {
            continue;
        }
        let mut units = rows.iter().filter(|r| {
            r.kind == Kind::Unit
                && aligned(r)
                && matches!(
                    r.text.trim().to_ascii_lowercase().as_str(),
                    "bar" | "barg" | "kpa" | "mpa" | "psig"
                )
                && (-0.1..0.85).contains(&((r.rect.x - value.rect.x - value.rect.w) / g))
        });
        let Some(unit) = units.next() else { continue };
        if units.next().is_some() {
            continue;
        }
        let mid = (c.x + unit.rect.x + unit.rect.w) * 0.5;
        let mut tags = rows.iter().filter(|r| {
            r.kind == Kind::Tag
                && reliable(r)
                && (1.0..2.35).contains(&((r.rect.y - c.y) / c.h))
                && (center(r.rect) - mid).abs() <= 0.9 * g
        });
        let Some(tag) = tags.next() else { continue };
        if tags.next().is_some()
            || !tag
                .text
                .trim()
                .strip_prefix("PSV-")
                .and_then(|s| s.split_once('-'))
                .is_some_and(|(area, id)| {
                    area.len() == 4
                        && area.bytes().all(|b| b.is_ascii_digit())
                        && id.len() == 2
                        && id.bytes().all(|b| b.is_ascii_digit())
                })
        {
            continue;
        }
        // Maintain the UID and text. Do not present a printed pressure as a PV.
        let value = &mut rows[index];
        value.kind = Kind::Label;
        value.numeric_only = false;
        value.number_bbox = None;
        value.remove = false;
        value.removal_requested = false;
        value.review_choice = Some(ReviewChoice::Keep);
    }
}

pub(super) fn resolve(rows: &mut [Region], rgb: &RgbImage) {
    fixed_relief_pressure(rows, rgb.dimensions());
    controls::protect_captions(rows, rgb.dimensions());
    for i in 0..rows.len() {
        let v = &rows[i];
        if v.manual
            || v.remove
            || v.removal_requested
            || v.kind != Kind::Label
            || v.review_choice != Some(ReviewChoice::Pending)
            || v.confidence.unwrap_or_default() < 0.90
            || !v.rect.valid()
            || !matches!(v.text.trim(), "B" | "M" | "m" | "SI")
        {
            continue;
        }
        let b = v.rect;
        let g = b.h * rgb.height() as f32 / rgb.width() as f32;
        let dy = |r: &Region| (r.rect.y - b.y) / b.h;
        let dx = |r: &Region| (r.rect.x - b.x) / g;
        let end = |r: &Region| (r.rect.x + r.rect.w - b.x) / g;
        let nearby = || {
            rows.iter().filter(|r| {
                !r.manual
                    && r.rect.valid()
                    && r.confidence.unwrap_or_default() >= 0.9
                    && r.review_choice != Some(ReviewChoice::Pending)
                    && dy(r).abs() < 4.5
                    && dx(r).abs() < 10.
            })
        };
        let column = |s: &str, y: f32| {
            nearby().any(|r| r.text.trim() == s && dx(r).abs() < 0.4 && (dy(r) - y).abs() < 0.6)
        };
        let kind = match v.text.trim() {
            "SI" if nearby().any(|r| {
                r.kind == Kind::Tag
                    && r.text.contains("IC-")
                    && (-1.6..0.).contains(&dy(r))
                    && end(r).abs() < 1.
            }) && nearby().any(|r| {
                r.kind == Kind::Alarm
                    && crate::safety::preserved_alarm_limit(r)
                    && dx(r).abs() < 0.4
                    && (0.7..1.8).contains(&dy(r))
            }) =>
            {
                Kind::Interlock
            }
            "m" if nearby().any(|r| {
                r.kind == Kind::Value
                    && numeric::is_standalone_numeric(&r.text)
                    && (-1.0..=0.1).contains(&end(r))
                    && dy(r).abs() < 0.25
            }) && nearby().any(|r| {
                ((r.kind == Kind::Label && r.text.ends_with("DRAFT"))
                    || (r.kind == Kind::Tag
                        && r.text.starts_with("LI-")
                        && is_measurement_tag(&r.text)))
                    && dx(r) < 0.
                    && end(r) > 0.
                    && (-2.0..-0.6).contains(&dy(r))
            }) =>
            {
                Kind::Unit
            }
            "B" if nearby().any(|r| {
                // protect_captions runs first. A proved BAD caption is
                // already a kept Label when its OCR prefix is considered.
                // Require the whole B box to lie inside the initial glyph,
                // in addition to the two aligned totalizer captions.
                r.text == "BAD"
                    && (r.kind == Kind::Status
                        || r.kind == Kind::Label
                            && r.review_choice == Some(ReviewChoice::Keep)
                            && !r.remove
                            && !r.removal_requested
                            && r.rect.contains(b.x, b.y)
                            && r.rect.contains(b.x + b.w, b.y + b.h)
                            && b.w <= r.rect.w * 0.45)
                    && r.rect.contains_center(b)
                    && dx(r).abs() < 0.25
                    && dy(r).abs() < 0.25
            }) && nearby().any(|r| {
                r.text.starts_with("DAY=") && dx(r).abs() < 0.4 && (0.6..1.8).contains(&dy(r))
            }) && nearby().any(|r| {
                r.text.starts_with("CUM=") && dx(r).abs() < 0.4 && (2.0..3.4).contains(&dy(r))
            }) =>
            {
                Kind::Label
            }
            "B" if nearby().any(|r| {
                r.kind == Kind::Tag && r.text.starts_with("FQI-") && (3.0..8.0).contains(&dx(r))
            }) && nearby().any(|r| r.text == "DAY" && (-3.0..0.).contains(&dx(r)))
                && nearby().any(|r| r.text == "CUM" && (-3.0..0.).contains(&dx(r)))
                && dotted_leader(rgb, b) =>
            {
                Kind::Label
            }
            "B" if nearby().any(|r| {
                r.kind == Kind::Tag
                    && r.text.starts_with("SDV-")
                    && normalize_tag(&r.text).is_some()
                    && (2.0..3.4).contains(&dy(r))
                    && (-8.0..-4.0).contains(&dx(r))
                    && end(r).abs() < 1.0
            }) && nearby().any(|r| {
                r.kind == Kind::Interlock
                    && r.text.trim() == "PSD"
                    && (3.5..4.5).contains(&dy(r))
                    && (-5.0..-3.0).contains(&dx(r))
            }) && dotted_leader(rgb, b)
                && signal_arrow(rgb, b) =>
            {
                Kind::Label
            }
            "B" if column("A", -2.) && column("C", 2.) && column("D", 4.) => Kind::Label,
            "M" | "B" if symbol(rgb, b, false, false, false) => Kind::Label,
            "B" if nearby().any(|r| {
                r.kind == Kind::Tag
                    && is_measurement_tag(&r.text)
                    && dy(r).abs() < 0.5
                    && end(r).abs() < 0.75
            }) && nearby().any(|r| {
                r.kind == Kind::Unit
                    && r.independently_confirmed
                    && (1.0..3.).contains(&dy(r))
                    && end(r).abs() < 1.5
            }) && symbol(rgb, b, true, false, false) =>
            {
                Kind::Label
            }
            "M" if nearby().any(|r| {
                r.kind == Kind::Tag && r.text.starts_with("XY-") && (1.6..3.).contains(&dy(r))
            }) && symbol(
                rgb,
                b,
                false,
                true,
                rows.iter().any(|m| {
                    !m.manual
                        && m.kind == Kind::Tag
                        && m.confidence.unwrap_or_default() >= 0.95
                        && m.review_choice.is_none()
                        && (-6.5..-4.5).contains(&dy(m))
                        && dx(m) < 0.
                        && end(m) > 0.
                        && m.text.strip_prefix("CM-").is_some_and(|motor| {
                            motor.len() >= 4
                                && nearby().any(|t| {
                                    t.kind == Kind::Tag
                                        && (1.6..3.).contains(&dy(t))
                                        && dx(t) < 0.
                                        && end(t) > 0.
                                        && t.text
                                            .strip_prefix("XY-")
                                            .and_then(|s| s.split_once('-'))
                                            .is_some_and(|(id, _)| motor == id)
                                })
                        })
                }),
            ) =>
            {
                Kind::Label
            }
            // A separate, verified mode lies BELOW the controller. The
            // annotation above its tag belongs to the same relay loop.
            "M" if nearby().any(|r| {
                r.kind == Kind::Status
                    && r.independently_confirmed
                    && r.remove
                    && matches!(r.text.trim(), "M*" | "A*")
                    && (2.0..3.8).contains(&dy(r))
                    && dx(r).abs() < 1.5
            }) && nearby().any(|r| {
                r.kind == Kind::Tag
                    && (0.6..1.6).contains(&dy(r))
                    && dx(r) < 0.
                    && end(r) > 0.
                    && r.text.split_once("IC-").is_some_and(|(prefix, id)| {
                        !prefix.is_empty()
                            && id.len() >= 6
                            && nearby().any(|t| {
                                t.kind == Kind::Tag
                                    && (-4.5..-2.).contains(&dy(t))
                                    && t.text
                                        .strip_prefix(prefix)
                                        .and_then(|s| s.strip_prefix("Y-"))
                                        .is_some_and(|base| base.len() >= 6 && id.starts_with(base))
                            })
                    })
            }) =>
            {
                Kind::Label
            }
            _ => continue,
        };
        rows[i].kind = kind;
        rows[i].review_choice = Some(ReviewChoice::Keep);
    }
}

/// A tank or signal line can touch a closed override badge. Require a
/// timer on the same row. Read only the interior; never extend the eraser
/// to an adjoining process stroke.
pub(super) fn override_body(rgb: &RgbImage, b: BoxN, rows: &[Region]) -> Option<(BoxN, RgbImage)> {
    let timed = rows.iter().any(|r| {
        let s = r.text.trim();
        r.kind == Kind::Status
            && !r.manual
            && r.confidence.unwrap_or_default() >= 0.95
            && (r.rect.y - b.y).abs() < b.h * 0.4
            && (1.0..2.1).contains(&((r.rect.x - b.x) / b.w))
            && matches!(s.len(), 5 | 8)
            && matches!(s.split(':').count(), 2 | 3)
            && s.split(':')
                .all(|value| value.len() == 2 && value.bytes().all(|n| n.is_ascii_digit()))
    });
    if !timed {
        return None;
    }
    let ((l, t, r, d), fill) = badge_interior(rgb, b)?;
    let (w, h) = rgb.dimensions();
    let rect = BoxN {
        x: l as f32 / w as f32,
        y: t as f32 / h as f32,
        w: (r - l) as f32 / w as f32,
        h: (d - t) as f32 / h as f32,
    };
    if rect.iou(b) < 0.50 {
        return None;
    }
    let mut body = image::imageops::crop_imm(rgb, l, t, r - l, d - t).to_image();
    for p in body.pixels_mut() {
        let lum = i32::from(processing::luma(p.0));
        let contrast = if fill == 192 {
            (lum - 192) * 6
        } else {
            (128 - lum) * 2
        };
        p.0 = [(240 + contrast).clamp(0, 255) as u8; 3];
    }
    Some((rect, body))
}

// Share the exact inner edges with the eraser and its post-cleanup audit.
// The pale lettering can touch a signal. A narrow darker vertical stroke
// is accepted only where its continuation is visible outside the plaque.
pub(crate) fn badge_interior(rgb: &RgbImage, b: BoxN) -> Option<(Bounds, u8)> {
    for (ink, fill) in [(150u8, 192u8), (95, 128)] {
        let Some((x, y, r, d)) = enclosure(rgb, b, ink, true) else {
            continue;
        };
        let (sw, sh) = (r - x, d - y);
        if !(32..=90).contains(&sh) || sw < 2 * sh || sw > 3 * sh || sw > 320 {
            continue;
        }
        let on = |i, j| rgb.get_pixel(i, j).0 == [ink; 3];
        let left = (x..x + sh / 6).find(|&i| (y..d).any(|j| !on(i, j)))?;
        let right = (r - sh / 6..r).rev().find(|&i| (y..d).any(|j| !on(i, j)))? + 1;
        let top = (y..y + sh / 6).find(|&j| (x..r).any(|i| !on(i, j)))?;
        let bottom = (d - sh / 6..d).rev().find(|&j| (x..r).any(|i| !on(i, j)))? + 1;
        let mut surface = 0;
        let mut crossing = vec![];
        for i in left..right {
            let mut dark = false;
            for j in top..bottom {
                let p = rgb.get_pixel(i, j).0;
                if fill == 192 && (processing::px_sat(p) > 0 || !(95..=192).contains(&p[0])) {
                    return None;
                }
                if fill == 128 && processing::luma(p) < 95 {
                    return None;
                }
                dark |= processing::luma(p) < ink;
                surface += u32::from(p == [fill; 3]);
            }
            if dark {
                let signal = |j| rgb.get_pixel_checked(i, j).is_some_and(|p| p.0 == [95; 3]);
                if !(d..d + sh / 6).all(signal)
                    || (top..bottom).filter(|&j| signal(j)).count() < sh as usize / 4
                {
                    return None;
                }
                crossing.push(i);
            }
        }
        if crossing
            .first()
            .zip(crossing.last())
            .is_some_and(|(a, z)| z - a >= sh / 8)
            || surface * 3 < (right - left) * (bottom - top)
        {
            return None;
        }
        return Some(((left, top, right, bottom), fill));
    }
    None
}

// Distinguish a continuation letter at the end of a dotted leader
// from a controller mode. The other end points down at the shutdown
// valve with a solid grey arrowhead tapering to the signal centre.
fn signal_arrow(rgb: &RgbImage, b: BoxN) -> bool {
    let (x, y, _, d) = b.to_pixel_rect(rgb.width(), rgb.height());
    let g = d - y;
    if !(16..=84).contains(&g) || x < 5 * g || d + g * 2 >= rgb.height() {
        return false;
    }
    let ink = |i, j| rgb.get_pixel(i, j).0 == [128; 3];
    (x - 9 * g / 2..x - 3 * g).any(|cx| {
        (y + g / 2..d).any(|j| ink(cx, j))
            && (d + g / 2..d + g).any(|j| {
                (cx - g / 3..=cx + g / 3).all(|i| ink(i, j))
                    && (j..=j + g * 2 / 3).all(|t| ink(cx, t))
                    && [cx - g / 3, cx + g / 3]
                        .into_iter()
                        .all(|i| rgb.get_pixel(i, j + g * 2 / 3).0 == [192; 3])
            })
    })
}

// A dotted signal terminates next to the totalizer identifier. Demand
// several short dashes at a common pitch, clear of the actual letter.
fn dotted_leader(rgb: &RgbImage, b: BoxN) -> bool {
    let (x, y, _, d) = b.to_pixel_rect(rgb.width(), rgb.height());
    let g = d - y;
    if !(16..=84).contains(&g) || x < 5 * g {
        return false;
    }
    (y + g / 3..d).any(|j| {
        let mut starts = vec![];
        let mut width = 0;
        for i in x - 5 * g..x - g {
            match rgb.get_pixel(i, j).0 {
                [128, 128, 128] => {
                    if width == 0 {
                        starts.push(i);
                    }
                    width += 1;
                }
                [192, 192, 192] => {
                    if width > g / 3 {
                        return false;
                    }
                    width = 0;
                }
                _ => return false,
            }
        }
        starts.len() >= 5
            && starts
                .windows(2)
                .all(|w| (g / 2..=g).contains(&(w[1] - w[0])))
            && starts
                .windows(3)
                .all(|w| (w[1] - w[0]).abs_diff(w[2] - w[1]) <= 2)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn proposal(text: &str) -> Region {
        serde_json::from_value(serde_json::json!({"text":text,"kind":"Label","confidence":0.99,"review_choice":"Pending","remove":false,"rect":{"x":0.375,"y":0.375,"w":0.25,"h":0.25}})).unwrap()
    }
    fn item(text: &str, kind: Kind, x: f32, y: f32, w: f32) -> Region {
        let mut r = proposal(text);
        r.rect = BoxN { x, y, w, h: 0.05 };
        r.kind = kind;
        r.review_choice = None;
        r.numeric_only = kind == Kind::Value;
        r.remove = r.numeric_only;
        r.removal_requested = r.remove;
        r.number_bbox = r.numeric_only.then_some(r.rect);
        r
    }
    fn pressure_line() -> Vec<Region> {
        vec![
            item("SET @", Kind::Label, 0.20, 0.3, 0.15),
            item("12.5", Kind::Value, 0.36, 0.3, 0.08),
            item("barg", Kind::Unit, 0.45, 0.3, 0.09),
            item("PSV-1111-06", Kind::Tag, 0.25, 0.39, 0.24),
        ]
    }

    #[test]
    fn totalizer_caption_keeps_the_nested_b_without_touching_an_adjacent_mode() {
        let image = RgbImage::from_pixel(1000, 1000, Rgb([192; 3]));
        let mut rows = [
            item("LEGEND PAGE", Kind::Label, 0.10, 0.02, 0.40),
            item("High Alarm", Kind::Label, 0.30, 0.15, 0.25),
            item("BAD", Kind::Status, 0.30, 0.40, 0.14),
            item("B", Kind::Label, 0.305, 0.405, 0.039),
            item("DAY=Last good count", Kind::Label, 0.30, 0.46, 0.45),
            item("CUM=Last good count", Kind::Label, 0.30, 0.52, 0.45),
            item("Execution", Kind::Label, 0.30, 0.70, 0.25),
        ];
        rows[3].review_choice = Some(ReviewChoice::Pending);
        rows[3].rect.h = 0.04;
        let old = rows.clone();
        resolve(&mut rows, &image);
        assert_eq!(rows[2].kind, Kind::Label);
        assert_eq!(rows[2].review_choice, Some(ReviewChoice::Keep));
        let mut expected = old[3].clone();
        expected.review_choice = Some(ReviewChoice::Keep);
        assert_eq!(rows[3], expected);
        let first = rows.clone();
        resolve(&mut rows, &image);
        assert_eq!(rows, first);
        for case in 0..7 {
            let mut changed = old.clone();
            match case {
                0 => changed[3].manual = true,
                1 => changed[3].rect.x = 0.298,
                2 => changed[3].rect.w = 0.08,
                3 => changed[4].text = "DAY".into(),
                4 => changed[5].rect.x += 0.1,
                5 => changed[2].manual = true,
                _ => changed[3].rect.x = 0.445,
            }
            let original = changed[3].clone();
            resolve(&mut changed, &image);
            assert_eq!(changed[3], original, "negative case {case}");
        }
    }

    #[test]
    fn printed_relief_pressure_is_protected_without_erasing_its_identity() {
        let mut rows = pressure_line();
        rows[1].review_choice = Some(ReviewChoice::Remove);
        let before = rows.clone();
        fixed_relief_pressure(&mut rows, (1000, 1000));
        assert_eq!(rows[0], before[0]);
        assert_eq!(rows[2..], before[2..]);
        let v = &rows[1];
        assert_eq!(
            (v.uid, v.rect, &v.text),
            (before[1].uid, before[1].rect, &before[1].text)
        );
        assert_eq!(v.review_choice, Some(ReviewChoice::Keep));
        assert_eq!(v.kind, Kind::Label);
        assert!(
            !v.manual
                && !v.numeric_only
                && v.number_bbox.is_none()
                && !v.remove
                && !v.removal_requested
        );
        let kept = rows.clone();
        fixed_relief_pressure(&mut rows, (1000, 1000));
        assert_eq!(rows, kept);
    }

    #[test]
    fn controller_setpoints_conflicts_and_review_decisions_are_untouched() {
        for case in 0..11 {
            let mut v = pressure_line();
            match case {
                0 => v[3].text = "PCV-1111-06".to_owned(),
                1 => v[3].text = "PSV-1111-".to_owned(),
                2 => v[3].rect.x += 0.2,
                3 => v[3].confidence = Some(0.6),
                4 => v[2].text = "DegC".to_owned(),
                5 => v[1].manual = true,
                6 => v[1].review_choice = Some(ReviewChoice::Pending),
                7 => v.push(v[3].clone()),
                8 => v.push(v[1].clone()),
                9 => v[0].text = "RESET @".to_owned(),
                _ => v[2].rect.y += 0.1,
            }
            let before = v.clone();
            fixed_relief_pressure(&mut v, (1000, 1000));
            assert_eq!(v, before, "case {case}");
        }
    }

    #[test]
    fn a_lowercase_metre_next_to_a_level_value_is_not_a_mode_badge() {
        let image = RgbImage::from_pixel(400, 400, Rgb([192; 3]));
        for (tag, expected) in [("LI-1111-02", Kind::Unit), ("PI-1111-02", Kind::Label)] {
            let mut rows = [
                item(tag, Kind::Tag, 0.20, 0.2, 0.28),
                item("2.78", Kind::Value, 0.21, 0.27, 0.1),
                item("m", Kind::Label, 0.32, 0.27, 0.03),
            ];
            rows[2].review_choice = Some(ReviewChoice::Pending);
            resolve(&mut rows, &image);
            assert_eq!(rows[2].kind, expected);
            assert!(!rows[2].remove);
            assert!(rows[1].remove);
            assert_eq!(
                rows[2].review_choice == Some(ReviewChoice::Keep),
                expected == Kind::Unit
            );
        }
    }

    #[test]
    fn a_closed_wired_symbol_is_distinct_from_a_button_or_broken_frame() {
        let mut img = RgbImage::from_pixel(128, 128, Rgb([192; 3]));
        for y in 42..86 {
            for x in 42..86 {
                let surface = if (45..83).contains(&x) && (45..83).contains(&y) {
                    210
                } else {
                    0
                };
                img.put_pixel(x, y, Rgb([surface; 3]));
            }
        }
        let mut rows = [proposal("M")];
        resolve(&mut rows, &img);
        assert_eq!(rows[0].review_choice, Some(ReviewChoice::Pending));
        for x in (20..42).chain(86..108) {
            img.put_pixel(x, 64, Rgb([95; 3]));
        }
        let mut manual = proposal("M");
        manual.manual = true;
        let mut rows = [proposal("M"), manual.clone(), proposal("B")];
        resolve(&mut rows, &img);
        assert_eq!(rows[1], manual);
        assert!(rows.iter().all(|v| !v.remove));
        for i in [0, 2] {
            assert_eq!(rows[i].review_choice, Some(ReviewChoice::Keep));
        }
        for y in 42..45 {
            img.put_pixel(70, y, Rgb([192; 3]));
        }
        assert!(!symbol(&img, rows[0].rect, false, false, false));
    }

    #[test]
    fn a_column_of_letters_needs_both_neighbors_and_a_consistent_pitch() {
        let img = RgbImage::new(128, 128);
        let mut row = proposal("B");
        row.rect.h = 0.06;
        let mut items = vec![row.clone()];
        for (s, y) in [("A", 0.255), ("C", 0.495), ("D", 0.615)] {
            let mut c = row.clone();
            c.text = s.into();
            c.rect.y = y;
            c.review_choice = None;
            items.push(c);
        }
        resolve(&mut items[..3], &img);
        assert_eq!(items[0], row);
        resolve(&mut items, &img);
        assert_eq!(items[0].review_choice, Some(ReviewChoice::Keep));
    }

    #[test]
    fn an_unrelated_stroke_crossing_a_pale_override_vetoes_the_interior() {
        let mut img = RgbImage::from_pixel(256, 128, Rgb([192; 3]));
        for y in 40..88 {
            for x in 70..186 {
                if !(73..183).contains(&x) || !(43..85).contains(&y) {
                    img.put_pixel(x, y, Rgb([150; 3]));
                }
            }
        }
        let rect = BoxN {
            x: 70. / 256.,
            y: 40. / 128.,
            w: 116. / 256.,
            h: 48. / 128.,
        };
        assert_eq!(badge_interior(&img, rect), Some(((73, 43, 183, 85), 192)));
        for y in 54..84 {
            img.put_pixel(80, y, Rgb([95; 3]));
        }
        assert!(badge_interior(&img, rect).is_none());
        for y in 88..105 {
            img.put_pixel(80, y, Rgb([95; 3]));
        }
        assert!(badge_interior(&img, rect).is_some());
        img.put_pixel(150, 67, Rgb([0; 3]));
        assert!(badge_interior(&img, rect).is_none());
    }
}

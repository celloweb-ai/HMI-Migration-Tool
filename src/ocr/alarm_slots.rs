//! G18 AB1 pp. 132, 137 and 187. A live alarm type occupies a specific
//! slot outside the active rim. A printed limit or a litre never suffices.
use super::*;
use crate::model::ReviewChoice;

#[cfg(test)]
mod corpus;
pub(crate) mod printed;

type Rect = (u32, u32, u32, u32);
fn field(src: &RgbImage, tag: Rect) -> Option<Rect> {
    let (w, h) = src.dimensions();
    let (l, t, r, b) = tag;
    let g = b - t;
    if !(15..=82).contains(&g) || r - l < 3 * g || b + g * 6 >= h {
        return None;
    }
    let x = (l + r) / 2;
    let y = (b.saturating_sub(g / 5)..b + g).find(|&j| {
        matches!(
            src.get_pixel(x, j).0,
            [0, 191, 191] | [255, 198, 39] | [238, 49, 36] | [255, 0, 255]
        )
    })?;
    let rim = src.get_pixel(x, y).0;
    let ink = |i, j| src.get_pixel(i, j).0 == rim;
    let bottom =
        (y + g * 3 / 2..y + g * 5).find(|&j| ink(x, j) && (x - g..x + g).all(|i| ink(i, j)))?;
    let cy = (bottom + y) / 2;
    // The icon can use the same cyan as the rim. A short stroke inside
    // the field is not an edge of the indicator.
    let rail =
        |i| ink(i, cy) && (y + (bottom - y) / 5..bottom - (bottom - y) / 5).all(|j| ink(i, j));
    let a = (x.saturating_sub((bottom - y + 1) * 8)..x)
        .rev()
        .find(|&i| rail(i))?;
    let end = (x..(x + (bottom - y + 1) * 8).min(w)).find(|&i| rail(i))?;
    let left = (a.saturating_sub(15)..a).rev().find(|&i| !ink(i, cy))? + 1;
    let right = (end..(end + 16).min(w)).find(|&i| !ink(i, cy))?;
    let depth = bottom - y + 1;
    if !(50..=152).contains(&depth)
        || right + depth >= w
        || !(depth * 3..=depth * 8).contains(&(right - left))
        || r.abs_diff(right) > depth
        || l <= left
        || !(y + depth / 5..bottom - depth / 5).all(|j| ink(left, j) && ink(right - 1, j))
    {
        return None;
    }
    // A narrow instrument signal may cross the top rail. Require the
    // same dark neutral ink on both sides of every obscured column.
    // Nothing here changes the signal, the frame, or the process line.
    let mut gaps = 0;
    for i in left + depth / 3..right - depth / 3 {
        if ink(i, y) {
            continue;
        }
        let p = src.get_pixel(i, y).0;
        gaps += 1;
        if gaps > depth / 10
            || y < 2
            || !matches!(p, [95, 95, 95] | [96, 96, 96] | [105, 105, 105])
            || !(y - 2..=y + 2).all(|j| src.get_pixel(i, j).0 == p)
        {
            return None;
        }
    }
    // Priority glyph: the triangle or square inside the left end is
    // shaded relative to its rim and contains a separate black mark.
    let mut color = 0;
    let mut black = 0;
    for j in y + depth / 5..bottom - depth / 5 {
        for i in left + depth / 6..left + depth {
            let p = src.get_pixel(i, j).0;
            if p == [0; 3] {
                black += 1
            } else if p == rim
                || p.iter()
                    .zip(rim)
                    .all(|(&v, o)| v.abs_diff((o as u16 * 9 / 10) as u8) <= 3)
            {
                color += 1
            }
        }
    }
    (black > depth * depth / 40 && color > depth * depth / 30).then_some((
        left,
        y,
        right,
        bottom + 1,
    ))
}

// Stroke topology is independent of the text detector. Require full stems,
// the low foot of L or the centre bridge of H, and open counters.
fn symbol(src: &RgbImage, field: Rect) -> Option<(&'static str, Rect)> {
    let (_, y, x, b) = field;
    let g = b - y;
    let (t, d, r) = (y + g / 5, b - g / 15, x + g * 9 / 10);
    if r >= src.width() || d >= src.height() || g < 20 {
        return None;
    }
    glyphs(src, (x, t, r, d), g)
}

fn glyphs(src: &RgbImage, (x, t, r, d): Rect, g: u32) -> Option<(&'static str, Rect)> {
    read_glyphs(src, (x, t, r, d), g, true, None)
}

fn read_glyphs(
    src: &RgbImage,
    (x, t, r, d): Rect,
    g: u32,
    slot: bool,
    component: Option<Rect>,
) -> Option<(&'static str, Rect)> {
    if x + 4 >= r || t + 4 >= d || r >= src.width() || d >= src.height() {
        return None;
    }
    // A recessed readout can sit on either of the source's neutral planes.
    // Prove that plane locally rather than assuming the default canvas.
    let canvas = if slot {
        192
    } else {
        let mut histogram = [0usize; 256];
        for j in t..d {
            for i in x..r {
                let p = src.get_pixel(i, j).0;
                if p == [p[0]; 3] && (180..=235).contains(&p[0]) {
                    histogram[usize::from(p[0])] += 1;
                }
            }
        }
        let (value, count) = histogram.into_iter().enumerate().max_by_key(|v| v.1)?;
        if count * 2 < ((r - x) * (d - t)) as usize {
            return None;
        }
        value as u8
    };
    let dark = |i, j| {
        let p = src.get_pixel(i, j).0;
        crate::pixel_ops::luma(p) < 120
            && (slot || p.into_iter().all(|v| v <= 128))
            && component.is_none_or(|(l, t, r, b)| i >= l && i < r && j >= t && j < b)
    };
    // A horizontal dashed signal can cross the slot above the letters.
    // Exclude only rows made exclusively of the known signal and canvas
    // colours. Never extend the erased area up to that signal.
    let signal = |j| {
        let mut n = 0;
        for i in x + 2..r {
            match src.get_pixel(i, j).0 {
                p if p == [canvas; 3] => {}
                [95, 95, 95] | [96, 96, 96] | [105, 105, 105] => n += 1,
                _ => return false,
            }
        }
        n * 2 >= r - x
    };
    let mut rows = (t..d).filter(|&j| (x + 2..r).any(|i| dark(i, j)) && !signal(j));
    let (top, base) = (rows.next()?, rows.next_back()?);
    let h = base - top + 1;
    let maximum = if slot { g / 2 } else { g * 2 / 3 };
    let gap = if slot { 2 } else { 1 };
    if !(g / 4..=maximum).contains(&h) || top < t + gap || base + gap >= d {
        return None;
    }
    if (top.saturating_sub(2)..=base + 2).any(signal) {
        return None;
    }
    let cols: Vec<_> = (x + 2..r)
        .filter(|&i| (top..=base).any(|j| dark(i, j)))
        .collect();
    let first = *cols.first()?;
    let last = *cols.last()?;
    if (slot && (first < x + 4 || first > x + g / 4 || last + 3 >= r))
        || (!slot && (first <= x || last + 1 >= r))
    {
        return None;
    }
    let mut word = String::new();
    for glyph in cols.chunk_by(|a, b| *a + 1 == *b) {
        let n = glyph.len();
        if n * 2 < h as usize || n > h as usize || word.len() == 2 {
            return None;
        }
        let stem = |i| (top..=base).filter(|&j| dark(i, j)).count() * 10 >= 9 * h as usize;
        if !glyph[..n / 3].iter().any(|&i| stem(i)) {
            return None;
        }
        let mid = &glyph[n * 2 / 5..n * 3 / 5 + 1];
        let clear = |j| mid.iter().all(|&i| !dark(i, j));
        let bridge = |j| glyph.iter().filter(|&&i| dark(i, j)).count() * 10 >= n * 9;
        if !clear(top + h / 5) {
            return None;
        }
        let high = glyph[n * 2 / 3..].iter().any(|&i| stem(i));
        let c = if high && clear(base - h / 5) && (top + h / 3..=base - h / 3).any(bridge) {
            'H'
        } else if !high
            && (top + h / 4..top + h * 2 / 3).all(clear)
            && (base - h / 6..=base).any(bridge)
        {
            'L'
        } else {
            return None;
        };
        if !word.is_empty() && !word.starts_with(c) {
            return None;
        }
        word.push(c);
    }
    let text = match word.as_str() {
        "L" => "L",
        "H" => "H",
        "HH" => "HH",
        "LL" => "LL",
        _ => return None,
    };
    let background = |i, j| src.get_pixel(i, j).0 == [canvas; 3];
    let mut a = first;
    let mut c = last + 1;
    while a > x + 1 && (top..=base).any(|j| !background(a - 1, j)) {
        a -= 1
    }
    while (if slot { c < r } else { c + 1 < r }) && (top..=base).any(|j| !background(c, j)) {
        c += 1
    }
    if (slot && (a <= x + 2 || c >= r))
        || (!slot && (a <= x || c >= r))
        || !(a - 1..=c).all(|i| background(i, top - 1) && background(i, base + 1))
        || !(top..=base).all(|j| background(a - 1, j) && background(c, j))
    {
        return None;
    }
    Some((text, (a, top, c, base + 1)))
}

// OCR padding is not the physical alarm slot. Find a complete, isolated
// glyph group within that proposal; a nearby wire/rim is a separate component.
// Every accepted group is still reread from the untouched source, with its
// complete topology and a closed neutral ring. No pixels are changed here.
fn typed_glyphs(src: &RgbImage, token: Rect, edge: u32, word: &str) -> Option<Rect> {
    let (x, y, r, d) = token;
    let g = d - y;
    let pad = (g / 4).clamp(6, 16);
    let (l, t, u, b) = (
        x.saturating_sub(pad).max(edge + 1),
        y.saturating_sub(pad),
        (r + pad).min(src.width() - 1),
        (d + pad).min(src.height() - 1),
    );
    let (w, h) = ((u - l) as usize, (b - t) as usize);
    if w == 0 || h == 0 || w * h > 65536 {
        return None;
    }
    let ink = |i: usize, j: usize| {
        let p = src.get_pixel(l + i as u32, t + j as u32).0;
        p.into_iter().all(|v| v <= 128) && crate::pixel_ops::luma(p) < 120
    };
    let mut seen = vec![false; w * h];
    let mut flood = crate::cv::components::FloodFill::default();
    let mut components = Vec::new();
    for j in 0..h {
        for i in 0..w {
            if seen[j * w + i] || !ink(i, j) {
                continue;
            }
            let cc = flood.take((w, h), (i, j), &mut seen, 1, |a, b, _, _| ink(a, b));
            let (a, c, e, f) = cc.bounds;
            let (cw, ch) = (e - a + 1, f - c + 1);
            // A clipped wire cannot provide the complete character proof.
            if a == 0
                || c == 0
                || e + 1 == w
                || f + 1 == h
                || ch * 2 < g as usize
                || ch * 3 > g as usize * 4
                || cw * 2 < ch
                || cw > ch * 2
                || cc.points.len() < ch * 2
                || cc
                    .points
                    .iter()
                    .filter(|&&(a, b)| {
                        src.get_pixel(l + a as u32, t + b as u32)
                            .0
                            .into_iter()
                            .all(|v| v <= 75)
                    })
                    .count()
                    < ch
            {
                continue;
            }
            if components.len() == 8 {
                return None;
            }
            components.push((
                l + a as u32,
                t + c as u32,
                l + e as u32 + 1,
                t + f as u32 + 1,
            ));
        }
    }
    let mut matched = None;
    for i in 0..components.len() {
        for j in i..components.len() {
            let a = components[i];
            let c = components[j];
            let bounds = (a.0.min(c.0), a.1.min(c.1), a.2.max(c.2), a.3.max(c.3));
            let support = (g / 8).clamp(6, 12);
            if bounds.0 < support
                || bounds.1 < support
                || bounds.2 + support >= src.width()
                || bounds.3 + support >= src.height()
            {
                continue;
            }
            let window = (
                bounds.0 - support,
                bounds.1 - support,
                bounds.2 + support,
                bounds.3 + support,
            );
            if let Some((text, area)) = read_glyphs(src, window, g * 2, false, Some(bounds)) {
                if text == word {
                    if matched.is_some_and(|previous| previous != area) {
                        return None;
                    }
                    matched = Some(area);
                }
            }
        }
    }
    matched
}

fn weak_glyph_shadow(src: &RgbImage, r: &Region, glyph: BoxN) -> bool {
    if r.kind != Kind::Label
        || r.manual
        || r.review_choice.is_some()
        || r.independently_confirmed
        // Use the same reliability boundary as the supporting OCR witnesses.
        // Confidence alone never retires a region: the full source footprint
        // below must also contain no ink independent of the proven letter.
        || !r.confidence.is_some_and(|v| v < 0.82)
        || r.text.trim().is_empty()
        || r.text.trim().chars().count() > 2
        || r.rect.iou(glyph) < 0.45
        || !glyph.contains_center(r.rect)
    {
        return false;
    }
    let (w, h) = src.dimensions();
    let (x, y, a, b) = glyph.to_pixel_rect(w, h);
    if x == 0 || y == 0 {
        return false;
    }
    let bg = src.get_pixel(x - 1, y - 1);
    if bg.0 != [bg.0[0]; 3] || !(180..=235).contains(&bg.0[0]) {
        return false;
    }
    let (l, t, end, bottom) = r.rect.to_pixel_rect(w, h);
    // No separate source ink exists outside the independently proven letter.
    // A nearby caption, symbol or explicit Keep still vetoes the promotion.
    (t..bottom).all(|j| {
        (l..end).all(|i| (x <= i && i < a && y <= j && j < b) || src.get_pixel(i, j) == bg)
    })
}

/// Some instruments omit the first dash. Validate the same instrument
/// classes in both spellings without changing the displayed tag.
pub(crate) fn measuring_point(tag: &str) -> bool {
    if is_measurement_tag(tag) {
        return true;
    }
    let Some((head, index)) = tag.trim().split_once('-') else {
        return false;
    };
    let Some(first) = head.find(|c: char| c.is_ascii_digit()) else {
        return false;
    };
    let (class, system) = head.split_at(first);
    system.len() == 4
        && (1..=3).contains(&index.len())
        && system
            .bytes()
            .chain(index.bytes())
            .all(|c| c.is_ascii_digit())
        && is_measurement_tag(&format!("{class}-{system}-{index}"))
}

// A reverse-video overlay may hide the priority icon while leaving a
// printed limit beside the unit. Test the numeric raster itself. A bevel,
// a pair of field rules or dark digits on a light plate are insufficient.
fn inverse_number(src: &RgbImage, value: &Region) -> bool {
    let (x, y, r, b) = value
        .number_bbox
        .unwrap_or(value.rect)
        .to_pixel_rect(src.width(), src.height());
    let (w, h) = (r - x, b - y);
    if !(24..=112).contains(&h) || !(h..=6 * h).contains(&w) {
        return false;
    }
    let rail = |j| (x + w / 10..r - w / 10).all(|i| src.get_pixel(i, j).0 == [0; 3]);
    if !(y..y + h / 3 - 1).any(|j| rail(j) && rail(j + 1))
        || !(b - h / 3..b - 1).any(|j| rail(j) && rail(j + 1))
    {
        return false;
    }
    let mut black = 0;
    let mut light = 0;
    for j in y..b {
        for i in x..r {
            let p = src.get_pixel(i, j).0;
            if p == [0; 3] {
                black += 1;
            } else if (y + h / 3..b - h / 3).contains(&j) && p[0] >= 128 && p == [p[0]; 3] {
                light += 1;
            }
        }
    }
    black * 2 >= w * h && light >= h / 2
}

// G18 §7.2.2–3: the secondary alarm object can be assigned to
// something other than the rim. Require an existing alarm OCR token,
// a measurement tag, a single unit inside the corresponding recessed
// readout, its value or mode, and a second recognition by stroke shape.
fn typed_field(src: &RgbImage, rows: &[Region], i: usize) -> Option<BoxN> {
    let token = &rows[i];
    if token.kind != Kind::Alarm
        || token.manual
        || token.review_choice == Some(ReviewChoice::Pending)
        || !matches!(token.text.as_str(), "L" | "LL" | "H" | "HH")
        || token.confidence.unwrap_or_default() < 0.5
    {
        return None;
    }
    let (w, h) = src.dimensions();
    let (x, y, r, d) = token.rect.to_pixel_rect(w, h);
    let g = d - y;
    if !(18..=75).contains(&g)
        || r - x > 3 * g
        || x < 3 * g
        || y < 4 * g
        || r + g >= w
        || d + g >= h
    {
        return None;
    }
    let cy = (y + d) / 2;
    let nearby = |p: &Region| {
        let (l, t, c, b) = p.rect.to_pixel_rect(w, h);
        (l, t, c, b, (t + b) / 2)
    };
    let trusted = |p: &Region| {
        !p.manual
            && p.review_choice != Some(ReviewChoice::Pending)
            && p.confidence.unwrap_or_default() >= 0.82
    };
    if !rows.iter().any(|p| {
        let (_, _, end, b, _) = nearby(p);
        trusted(p)
            && p.kind == Kind::Tag
            && measuring_point(&p.text)
            && end + 2 * g >= x
            && end <= x + g / 2
            && b < y
            && b + 3 * g > y
    }) {
        return None;
    }
    let mut units = rows.iter().filter(|p| {
        let (l, _, end, _, m) = nearby(p);
        p.kind == Kind::Unit && trusted(p) && m.abs_diff(cy) < g && end + g < x && l + 12 * g > x
    });
    let u = units.next()?;
    if units.next().is_some() {
        return None;
    }
    let (ux, _, ur, _, um) = nearby(u);
    let mut supported = false;
    for v in rows
        .iter()
        .filter(|v| !v.manual && v.independently_confirmed)
    {
        let (l, _, end, _, m) = nearby(v);
        if m.abs_diff(um) >= g / 2 {
            continue;
        }
        if v.authorized_for_removal() && end <= ux + g / 3 && end + g > ux {
            // Only the primary path, with its own full priority symbol,
            // can declare a live alarm beside a reversed numeric field.
            if v.kind == Kind::Value && inverse_number(src, v) {
                return None;
            }
            supported = true;
        } else if v.kind == Kind::Status
            && v.remove
            && matches!(v.text.as_str(), "M" | "M*")
            && l > ur
            && end < x
        {
            supported = true;
        }
    }
    if !supported {
        return None;
    }
    // A plain engineering table lacks the recessed field to the left.
    let edge = (x - g * 2..x).rev().find(|&a| {
        let mut gaps = 0;
        let rail = (um.saturating_sub(g / 3)..um + g / 3).all(|j| {
            let p = src.get_pixel(a, j).0;
            if matches!(p, [150, 150, 150] | [133, 133, 133] | [153, 153, 153]) {
                return true;
            }
            gaps += 1;
            gaps <= (g / 6).clamp(2, 8)
                && matches!(p, [95, 95, 95] | [96, 96, 96] | [105, 105, 105])
                && (a - 2..=a + 2).all(|i| src.get_pixel(i, j).0 == p)
        });
        rail && src.get_pixel(a - 6, um).0 == [221; 3]
    })?;
    if edge < ur || edge + 2 * g < x {
        return None;
    }
    let (l, t, c, b) = typed_glyphs(src, (x, y, r, d), edge, &token.text)?;
    // The secondary annunciator lies outside the recessed readout surface.
    // A misclassified litre L inside a neighbouring light cell is not proof
    // of an alarm, even if another instrument's wall is close to its left.
    if l <= edge || src.get_pixel(l - 1, t - 1) == src.get_pixel(edge - 6, um) {
        return None;
    }
    let area = BoxN {
        x: l as f32 / w as f32,
        y: t as f32 / h as f32,
        w: (c - l) as f32 / w as f32,
        h: (b - t) as f32 / h as f32,
    };
    if token.rect.iou(area) < 0.27
        || rows
            .iter()
            .enumerate()
            .any(|(j, p)| j != i && p.rect.iou(area) > 0. && !weak_glyph_shadow(src, p, area))
    {
        return None;
    }
    Some(area)
}

fn classify(v: &mut Region, rect: BoxN) {
    v.kind = Kind::ActiveAlarm;
    v.rect = rect;
    v.independently_confirmed = true;
    v.remove = false;
    v.removal_requested = false;
    v.review_choice = None;
}

pub(super) fn apply(src: &RgbImage, rows: &mut Vec<Region>) {
    let (w, h) = src.dimensions();
    for i in 0..rows.len() {
        let tag = &rows[i];
        if tag.kind != Kind::Tag
            || tag.manual
            || tag.confidence.unwrap_or_default() < 0.85
            || !tag.rect.valid()
            || !measuring_point(&tag.text)
        {
            continue;
        }
        let Some(f) = field(src, tag.rect.to_pixel_rect(w, h)) else {
            continue;
        };
        let (l, t, r, b) = f;
        if !rows.iter().any(|v| {
            let (x, y, a, d) = v.rect.to_pixel_rect(w, h);
            !v.manual && v.authorized_for_removal() && x >= l && a <= r && y >= t && d <= b
        }) {
            continue;
        }
        let Some((text, (x, y, a, d))) = symbol(src, f) else {
            continue;
        };
        let rect = BoxN {
            x: x as f32 / w as f32,
            y: y as f32 / h as f32,
            w: (a - x) as f32 / w as f32,
            h: (d - y) as f32 / h as f32,
        };
        let mut overlaps = rows
            .iter()
            .enumerate()
            .filter(|(_, q)| q.rect.iou(rect) > 0.);
        let at = overlaps.next();
        if overlaps.next().is_some() {
            continue;
        }
        if let Some((j, q)) = at {
            if q.kind != Kind::Alarm
                || q.text.trim() != text
                || q.manual
                || q.review_choice == Some(ReviewChoice::Pending)
                || q.rect.iou(rect) < 0.32
            {
                continue;
            }
            classify(&mut rows[j], rect);
        } else {
            rows.push(Region {
                kind: Kind::ActiveAlarm,
                text: text.into(),
                rect,
                remove: false,
                manual: false,
                numeric_only: false,
                number_bbox: None,
                independently_confirmed: true,
                confidence: None,
                uid: crate::model::new_region_id(),
                removal_requested: false,
                review_choice: None,
            });
        }
    }
    for i in 0..rows.len() {
        if let Some(rect) = typed_field(src, rows, i) {
            classify(&mut rows[i], rect);
        }
    }
    let confirmed: Vec<_> = rows
        .iter()
        .filter(|r| crate::safety::proven_active_alarm(r))
        .map(|r| r.rect)
        .collect();
    rows.retain(|r| {
        !confirmed
            .iter()
            .any(|&glyph| weak_glyph_shadow(src, r, glyph))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    fn row(text: &str, kind: Kind, b: Rect) -> Region {
        let (x, y, r, d) = b;
        let rect = BoxN {
            x: x as f32 / 1000.,
            y: y as f32 / 500.,
            w: (r - x) as f32 / 1000.,
            h: (d - y) as f32 / 500.,
        };
        Region {
            rect,
            kind,
            text: text.into(),
            uid: crate::model::new_region_id(),
            manual: false,
            remove: kind == Kind::Value,
            removal_requested: kind == Kind::Value,
            numeric_only: kind == Kind::Value,
            number_bbox: (kind == Kind::Value).then_some(rect),
            independently_confirmed: true,
            confidence: Some(0.99),
            review_choice: None,
        }
    }
    fn sample(word: &str) -> (RgbImage, Vec<Region>) {
        let mut im = RgbImage::from_pixel(1000, 500, Rgb([192; 3]));
        for i in 100..600 {
            for j in 160..250 {
                let p = if !(103..597).contains(&i) || !(163..247).contains(&j) {
                    [0, 191, 191]
                } else if (120..167).contains(&i) && (190..224).contains(&j) {
                    if i < 136 {
                        [0; 3]
                    } else {
                        [0, 171, 171]
                    }
                } else {
                    [221; 3]
                };
                im.put_pixel(i, j, Rgb(p));
            }
        }
        for (n, c) in word.chars().enumerate() {
            let start = 610 + n as u32 * 28;
            for i in 0..22 {
                for j in 0..30 {
                    if i < 4
                        || (c == 'L' && j >= 26)
                        || (c == 'H' && (i >= 18 || (13..17).contains(&j)))
                    {
                        im.put_pixel(start + i, 205 + j, Rgb([0; 3]));
                    }
                }
            }
        }
        (
            im,
            vec![
                row("LIC-4321-01", Kind::Tag, (330, 114, 580, 150)),
                row("0.0", Kind::Value, (300, 184, 378, 228)),
            ],
        )
    }
    #[test]
    fn same_alarm_layout_survives_changed_origin_scale_instrument_and_priority() {
        for word in ["L", "LL", "H", "HH"] {
            let (image, input) = sample(word);
            for (tag, color, scale, dx, dy) in [
                ("TI-9602-02", [238, 49, 36], 1, 131, 73),
                ("FI9173-58", [255, 0, 255], 1, 8, 126),
                ("PDI-9018-12", [255, 198, 39], 3, 47, 82),
            ] {
                let mut src = RgbImage::from_pixel(1350, 800, Rgb([192; 3]));
                let factor = if scale == 3 { 1.5f32 } else { 1. };
                let x = |v| dx + (v as f32 * factor) as u32;
                let y = |v| dy + (v as f32 * factor) as u32;
                for i in 100..700 {
                    for j in 160..250 {
                        let p = match image.get_pixel(i, j).0 {
                            [0, 191, 191] | [0, 171, 171] => color,
                            p => p,
                        };
                        for a in x(i)..x(i + 1) {
                            for b in y(j)..y(j + 1) {
                                src.put_pixel(a, b, Rgb(p));
                            }
                        }
                    }
                }
                let mut rows = input.clone();
                rows[0].text = tag.into();
                for r in &mut rows {
                    r.rect.x = (dx as f32 + r.rect.x * 1000. * factor) / 1350.;
                    r.rect.y = (dy as f32 + r.rect.y * 500. * factor) / 800.;
                    r.rect.w *= 1000. * factor / 1350.;
                    r.rect.h *= 500. * factor / 800.;
                    if r.kind == Kind::Value {
                        r.number_bbox = Some(r.rect);
                    }
                }
                apply(&src, &mut rows);
                assert_eq!(rows.len(), 3, "{word} {tag}");
                assert!(crate::safety::proven_active_alarm(&rows[2]));
                assert_eq!(rows[2].text, word);
            }
        }
    }

    #[test]
    fn four_active_alarm_types_are_classified_only_in_the_slot() {
        for w in ["H", "L", "HH", "LL"] {
            for has_ocr in [false, true] {
                let (src, mut rows) = sample(w);
                if has_ocr {
                    rows.push(row(
                        w,
                        Kind::Alarm,
                        (610, 205, 632 + 28 * (w.len() as u32 - 1), 235),
                    ))
                }
                apply(&src, &mut rows);
                assert_eq!(rows.len(), 3, "{w}");
                let r = &mut rows[2];
                assert_eq!(r.kind, Kind::ActiveAlarm, "{w}");
                assert_eq!(r.text, w);
                r.apply_operational_policy();
                assert!(crate::safety::proven_active_alarm(r));
                assert!(crate::safety::preserved_alarm_limit(r));
                assert!(!r.remove && !r.removal_requested);
                r.review_choice = Some(ReviewChoice::Keep);
                assert!(crate::safety::proven_active_alarm(r));
                assert!(crate::safety::preserved_alarm_limit(r));
            }
        }
    }
    #[test]
    fn a_crossing_signal_can_explain_a_gap_but_missing_ink_cannot() {
        let (mut img, mut rows) = sample("LL");
        rows[0].text = "PI4710-18".into();
        for i in 150..154 {
            for j in 160..163 {
                img.put_pixel(i, j, Rgb([192; 3]));
            }
        }
        apply(&img, &mut rows);
        assert_eq!(rows.len(), 2);
        for i in 150..154 {
            for j in 156..165 {
                img.put_pixel(i, j, Rgb([95; 3]));
            }
        }
        apply(&img, &mut rows);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[2].text, "LL");
        assert!(!measuring_point("PIXXX-18"));
    }

    #[test]
    fn a_dashed_signal_above_hh_and_same_colour_icon_preserve_the_slot_boundary() {
        let (mut img, mut rows) = sample("HH");
        for i in 136..167 {
            for j in 190..224 {
                img.put_pixel(i, j, Rgb([0, 191, 191]));
            }
        }
        for i in 600..710 {
            if i % 32 < 25 {
                for j in 185..189 {
                    img.put_pixel(i, j, Rgb([95; 3]));
                }
            }
        }
        rows.push(row("HH", Kind::Alarm, (603, 194, 665, 240)));
        apply(&img, &mut rows);
        assert_eq!(rows[2].kind, Kind::ActiveAlarm);
        assert_eq!(rows[2].text, "HH");
        assert!(rows[2].rect.to_pixel_rect(1000, 500).1 > 200);
    }

    #[test]
    fn no_promotion_without_separate_glyph_rim_live_readout_and_valid_tag() {
        for w in ["H", "L", "HH", "LL"] {
            for test in 0..8 {
                let (mut img, mut rows) = sample(w);
                rows.push(row(
                    w,
                    Kind::Alarm,
                    (610, 205, 632 + 28 * (w.len() as u32 - 1), 235),
                ));
                match test {
                    0 => rows[2].kind = Kind::Unit,
                    1 => rows[2].kind = Kind::Label,
                    2 => rows[2].manual = true,
                    3 => rows[2].review_choice = Some(ReviewChoice::Pending),
                    4 => rows[1].remove = false,
                    5 => rows[0].text = "LEGEND".into(),
                    6 => {
                        for j in 190..224 {
                            for i in 120..167 {
                                img.put_pixel(i, j, Rgb([221; 3]));
                            }
                        }
                    }
                    _ => {
                        for j in 160..250 {
                            for i in 597..600 {
                                img.put_pixel(i, j, Rgb([192; 3]));
                            }
                        }
                    }
                }
                let before = rows.clone();
                apply(&img, &mut rows);
                assert_eq!(rows, before, "{w} {test}");
            }
        }
        let (img, mut rows) = sample("LH");
        apply(&img, &mut rows);
        assert_eq!(rows.len(), 2);
    }

    fn recessed(word: &str, canvas: u8) -> (RgbImage, Vec<Region>) {
        let (mut image, mut rows) = sample(word);
        for p in image.pixels_mut() {
            if p.0 == [192; 3] {
                p.0 = [canvas; 3];
            }
        }
        // This readout has no priority icon. Its independent recessed wall,
        // tag, unit and confirmed value are the evidence for typed_field.
        for y in 190..224 {
            for x in 120..167 {
                image.put_pixel(x, y, Rgb([221; 3]));
            }
        }
        for y in 170..240 {
            for x in 577..581 {
                image.put_pixel(x, y, Rgb([150; 3]));
            }
        }
        rows[1] = row("0.0", Kind::Value, (300, 184, 440, 228));
        rows.push(row("barg", Kind::Unit, (450, 198, 545, 234)));
        rows.push(row(
            word,
            Kind::Alarm,
            (603, 198, 640 + 28 * (word.len() as u32 - 1), 242),
        ));
        (image, rows)
    }

    #[test]
    fn reversed_numeric_overlay_keeps_printed_limits_unless_priority_is_proved() {
        let overlay = |image: &mut RgbImage| {
            for j in 187..225 {
                for i in 286..445 {
                    let digit = (195..217).contains(&j) && i % 25 < 5;
                    image.put_pixel(i, j, Rgb([if digit { 192 } else { 0 }; 3]));
                }
            }
        };
        for word in ["L", "LL", "H", "HH"] {
            let (mut image, mut rows) = recessed(word, 192);
            assert!(typed_field(&image, &rows, 3).is_some());
            overlay(&mut image);
            assert!(inverse_number(&image, &rows[1]));
            let original = rows.clone();
            apply(&image, &mut rows);
            assert_eq!(
                rows, original,
                "Preserve the printed {word}, unit and numeric field"
            );
            for choice in [ReviewChoice::Keep, ReviewChoice::Remove] {
                let mut manual = original.clone();
                manual[3].choose(choice);
                let expected = manual.clone();
                apply(&image, &mut manual);
                assert_eq!(manual, expected);
            }
            // A complete active priority symbol is independent evidence.
            let (mut active, mut recognized) = sample(word);
            recognized[1] = original[1].clone();
            recognized.extend_from_slice(&original[2..]);
            overlay(&mut active);
            apply(&active, &mut recognized);
            assert!(crate::safety::proven_active_alarm(&recognized[3]), "{word}");
        }
    }

    #[test]
    fn recessed_alarm_glyphs_use_the_source_plane_and_not_ocr_padding_as_slot_position() {
        for word in ["L", "LL", "H", "HH"] {
            for canvas in [192, 210] {
                let (mut image, mut rows) = recessed(word, canvas);
                // A separate signal above the glyph must survive unchanged.
                for x in 580..740 {
                    for y in 183..187 {
                        if x % 36 < 28 {
                            image.put_pixel(x, y, Rgb([95; 3]));
                        }
                    }
                }
                let before = image.clone();
                apply(&image, &mut rows);
                assert!(
                    crate::safety::proven_active_alarm(&rows[3]),
                    "{word} {canvas}"
                );
                assert_eq!(image, before, "Classification must not edit source pixels");
                assert_eq!(rows[2].kind, Kind::Unit);
                assert_eq!(rows[2].text, "barg");
            }
        }
    }

    #[test]
    fn a_recessed_alarm_rejects_literals_manual_keep_missing_wall_and_wire_shapes() {
        for word in ["L", "LL", "H", "HH"] {
            for variant in 0..10 {
                let (mut image, mut rows) = recessed(word, 210);
                match variant {
                    0 => rows[3].kind = Kind::Unit,
                    1 => rows[3].kind = Kind::Label,
                    2 => rows[3].choose(ReviewChoice::Keep),
                    3 => rows[3].review_choice = Some(ReviewChoice::Pending),
                    4 => rows[0].text = "LAH LIMITS".into(),
                    5 => rows[1].remove = false,
                    6 => {
                        for y in 170..240 {
                            for x in 577..581 {
                                image.put_pixel(x, y, Rgb([221; 3]));
                            }
                        }
                    }
                    7 => {
                        // The shape of a gray process wire is not a black letter.
                        for y in 198..242 {
                            for x in 603..700 {
                                if image.get_pixel(x, y).0 == [0; 3] {
                                    image.put_pixel(x, y, Rgb([95; 3]));
                                }
                            }
                        }
                    }
                    8 => rows.push(row("protect", Kind::Protect, (609, 203, 690, 237))),
                    _ => {
                        // An L inside a light unit cell must remain, even if
                        // a detector gave it the generic Alarm category.
                        for y in 180..245 {
                            for x in 600..700 {
                                if image.get_pixel(x, y).0 == [210; 3] {
                                    image.put_pixel(x, y, Rgb([221; 3]));
                                }
                            }
                        }
                    }
                }
                let expected = rows.clone();
                apply(&image, &mut rows);
                assert_eq!(rows, expected, "{word} negative {variant}");
            }
        }
    }

    #[test]
    fn alarm_proof_retires_only_a_weak_shadow_of_the_same_source_ink() {
        for (text, confidence) in [("■", 0.35), ("I", 0.57), ("I", 0.81)] {
            let (image, mut rows) = recessed("L", 192);
            let mut shadow = row(text, Kind::Label, (610, 205, 632, 235));
            shadow.confidence = Some(confidence);
            shadow.independently_confirmed = false;
            shadow.remove = false;
            rows.push(shadow.clone());
            for variant in 0..7 {
                let mut protected = rows.clone();
                let mut source = image.clone();
                match variant {
                    0 => protected[4].choose(ReviewChoice::Keep),
                    1 => protected[4].review_choice = Some(ReviewChoice::Pending),
                    2 => protected[4].confidence = Some(0.82),
                    3 => protected[4].independently_confirmed = true,
                    4 => protected[4].kind = Kind::Unit,
                    5 => protected[4].kind = Kind::Tag,
                    _ => {
                        protected[4].rect = row("I", Kind::Label, (609, 204, 640, 236)).rect;
                        source.put_pixel(638, 220, Rgb([0; 3]));
                    }
                }
                let before = protected.clone();
                apply(&source, &mut protected);
                assert_eq!(protected, before, "{text} {confidence} negative {variant}");
            }
            apply(&image, &mut rows);
            assert!(crate::safety::proven_active_alarm(&rows[3]));
            assert!(!rows.iter().any(|r| r.uid == shadow.uid));
            assert_eq!(rows.len(), 4);
        }
    }

    #[test]
    fn subpixel_character_fringe_is_distinct_from_the_colored_readout_rim() {
        let (mut image, mut rows) = recessed("H", 192);
        for y in 205..235 {
            for x in 610..632 {
                if image.get_pixel(x, y).0 == [0; 3] {
                    image.put_pixel(x, y, Rgb([39, 0, 75]));
                }
            }
        }
        let before = image.clone();
        apply(&image, &mut rows);
        assert!(crate::safety::proven_active_alarm(&rows[3]));
        assert_eq!(image, before);
    }
}

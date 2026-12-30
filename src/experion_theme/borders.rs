use super::*;
use crate::domain_profile::PumpContext;
mod interrupted;

/// Keep the border proof intact while text cleanup changes neighboring ink.
/// Only pixels the existing classifier actually removes are recorded.
pub(crate) struct Reference {
    pixels: Vec<(u32, u32, [u8; 3])>,
}

impl Reference {
    #[cfg(test)]
    pub(crate) fn test_replacements(pixels: Vec<(u32, u32, [u8; 3])>) -> Self {
        Self { pixels }
    }

    pub(crate) fn capture(source: &RgbImage, page: &Page, _settings: &Settings) -> Self {
        // The classifier visits each masked pixel exactly once, in row order.
        // Keep the same delta as comparing a cleaned copy to the original.
        let mut pixels = Vec::new();
        classify_borders(source, page, |x, y, after| {
            let before = source.get_pixel(x, y).0;
            if before != after && sat(before) >= 10 {
                pixels.push((x, y, after));
            }
        });
        Self { pixels }
    }

    pub(crate) fn coordinates(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.pixels.iter().map(|&(x, y, _)| (x, y))
    }

    pub(crate) fn exclude(&mut self, mut owned: impl FnMut(u32, u32) -> bool) {
        self.pixels.retain(|&(x, y, _)| !owned(x, y));
    }

    pub(crate) fn apply(&self, image: &mut RgbImage, page: &Page) {
        let protected = collect_protect_boxes(page);
        let (w, h) = (image.width() as usize, image.height() as usize);
        for &(x, y, background) in &self.pixels {
            if !is_protected_pixel(x as usize, y as usize, w, h, &protected) {
                image.put_pixel(x, y, Rgb(background));
            }
        }
    }
}

/// An alarm border may overprint a narrow table rule. Only restore ink on
/// pixels already classified for removal. The entire intervening run must
/// have one color, with long, identical thin leads on both sides.
fn underlying_rule(source: &RgbImage, mask: &[bool], x: usize, y: usize) -> Option<[u8; 3]> {
    let (w, h) = (source.width() as usize, source.height() as usize);
    let lead = (w.min(h) / 120).clamp(8, 24);
    let p = source.get_pixel(x as u32, y as u32).0;
    if sat(p) < 48 {
        return None;
    }
    for vertical in [false, true] {
        let (along, across, len, span) = if vertical { (y, x, h, w) } else { (x, y, w, h) };
        if across < 4 || across + 4 >= span {
            continue;
        }
        let index = |u, v| if vertical { v + u * w } else { u + v * w };
        let pixel = |u: usize, v: usize| {
            let i = index(u, v);
            source.get_pixel((i % w) as u32, (i / w) as u32).0
        };
        let covered = |u| mask[index(u, across)] && pixel(u, across) == p;
        let (mut first, mut end) = (along, along + 1);
        while first > 0 && end - first <= 6 * lead && covered(first - 1) {
            first -= 1;
        }
        while end < len && end - first <= 6 * lead && covered(end) {
            end += 1;
        }
        if first < lead || end + lead > len || end - first > lead * 6 {
            continue;
        }
        let ink = pixel(first - 1, across);
        if sat(ink) > 12 || luma(ink) > 100 {
            continue;
        }
        if [first - lead..first, end..end + lead]
            .into_iter()
            .all(|side| {
                side.clone()
                    .all(|u| !mask[index(u, across)] && pixel(u, across) == ink)
                    && side
                        .filter(|&u| {
                            [across - 4, across + 4].into_iter().all(|v| {
                                let flank = pixel(u, v);
                                sat(flank) <= 18 && luma(flank) >= 180
                            })
                        })
                        .count()
                        * 4
                        >= lead * 3
            })
        {
            return Some(ink);
        }
    }
    None
}

// RGB subpixel antialiasing can turn a percent slash or a letter stem
// into a tiny coloured frame. A Unit alone never protects its alarm rim.
fn reserve_unit_strokes(src: &RgbImage, page: &Page, mask: &mut [bool]) {
    let (w, h) = src.dimensions();
    for unit in page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Unit && !r.remove)
    {
        let text = unit.text.trim();
        let percent = text == "%";
        let hour = unit.independently_confirmed
            && unit.confidence.unwrap_or_default() >= 0.9
            && text.ends_with("/h")
            && crate::numeric::is_known_unit(text);
        let lettering = text.len() >= 2
            && unit.confidence.unwrap_or_default() >= 0.85
            && crate::numeric::is_known_unit(text);
        if !percent && !hour && !lettering {
            continue;
        }
        let Some(area) = unit.rect.clipped_local(page.crop) else {
            continue;
        };
        let (l, t, r, b) = area.to_pixel_rect(w, h);
        let (width, height) = (r - l, b - t);
        if !(8..=160).contains(&height)
            || 2 * width < height
            || width > height * if percent { 2 } else { 6 }
            || !(t..b).any(|j| (l..r).any(|i| mask[j as usize * w as usize + i as usize]))
        {
            continue;
        }
        let (mut x, mut y, mut end, mut base) = (r, b, l, t);
        for j in t..b {
            for i in l..r {
                let p = src.get_pixel(i, j).0;
                if luma(p) < 88 {
                    x = x.min(i);
                    y = y.min(j);
                    end = end.max(i + 1);
                    base = base.max(j + 1);
                }
            }
        }
        if end <= x || base <= y || (end - x) * 2 < width || (base - y) * 2 < height {
            continue;
        }
        let (mut red, mut blue) = (0, 0);
        for j in y..base {
            for i in x..end {
                let p = src.get_pixel(i, j).0;
                if luma(p) < 128 {
                    red += u32::from(p[0].saturating_sub(p[2]) > 32);
                    blue += u32::from(p[2].saturating_sub(p[0]) > 32);
                }
            }
        }
        if red.min(blue) < base - y {
            continue;
        }
        if !percent && !hour {
            reserve_inner_fringe(src, mask, x, y, end, base);
            continue;
        }
        let left = if percent {
            super::triangle_text::percent_shape(
                src,
                x as usize,
                y as usize,
                (end - x) as usize,
                (base - y) as usize,
            )
            .map(|()| x)
        } else {
            hour_stem(src, x, y, end, base)
        };
        let Some(left) = left else {
            continue;
        };
        for j in y..base {
            let row = j as usize * w as usize;
            mask[row + left as usize..row + end as usize].fill(false);
        }
    }
}

// Subpixel text can form a short, apparently closed highlight inside one
// letter. A true rim reaches the outside of the ink box. Only cancel an
// isolated, glyph-sized mask with both polarities of dark antialiasing.
fn reserve_inner_fringe(src: &RgbImage, mask: &mut [bool], x: u32, y: u32, end: u32, base: u32) {
    let stride = src.width() as usize;
    let (mut left, mut right) = (end, x);
    let (mut red, mut blue) = (0, 0);
    for j in y..base {
        for i in x..end {
            if !mask[j as usize * stride + i as usize] {
                continue;
            }
            let p = src.get_pixel(i, j).0;
            if i == x || j == y || i + 1 == end || j + 1 == base {
                return;
            }
            left = left.min(i);
            right = right.max(i + 1);
            if luma(p) < 128 {
                red += u32::from(p[0].saturating_sub(p[2]) > 32);
                blue += u32::from(p[2].saturating_sub(p[0]) > 32);
            }
        }
    }
    let height = base - y;
    if left >= right || right - left > height || red.min(blue) * 4 < height {
        return;
    }
    // Learn the subpixel palette from the untouched strokes in this unit.
    // Never rescue a new hue belonging to the overlaid alarm.
    let mut palette = std::collections::HashSet::new();
    for j in y..base {
        for i in x..end {
            if !mask[j as usize * stride + i as usize] {
                palette.insert(src.get_pixel(i, j).0);
            }
        }
    }
    if (y..base).any(|j| {
        (left..right).any(|i| {
            mask[j as usize * stride + i as usize] && !palette.contains(&src.get_pixel(i, j).0)
        })
    }) {
        return;
    }
    for j in y..base {
        let row = j as usize * stride;
        mask[row + left as usize..row + right as usize].fill(false);
    }
}

// A terminal h needs a continuous left ascender, a clear upper right,
// a shoulder and two separate legs. Start just beyond the previous
// character to include the coloured fringe of the ascender.
fn hour_stem(src: &RgbImage, x: u32, y: u32, end: u32, base: u32) -> Option<u32> {
    let height = base - y;
    let core = |i| (y..base).any(|j| luma(src.get_pixel(i, j).0) < 88);
    let post = (x..end).rev().find(|&i| !core(i))? + 1;
    let left = (x..post).rev().find(|&i| core(i))? + 1;
    let width = end - post;
    if height < 12
        || width * 3 < height
        || width >= height
        || post - left > height / 2
        || left - x < height
    {
        return None;
    }
    let dark = |i, j| luma(src.get_pixel(i, j).0) < 126;
    let mid = post + width / 2;
    let right = end - width / 4;
    let stem = (post..post + width / 3).any(|i| (y..base).all(|j| dark(i, j)));
    let open_top = (y..y + height / 6).all(|j| (mid..end).all(|i| !dark(i, j)));
    let shoulder = (y + height / 6..y + height / 2).any(|j| (post..right).all(|i| dark(i, j)));
    let legs = (base - height / 3..base).all(|j| !dark(mid, j) && (right..end).any(|i| dark(i, j)));
    (stem && open_top && shoulder && legs).then_some(left)
}

/// Remove colored SCADA alarm/status highlight borders (cyan/blue, yellow/amber, red, green,
/// magenta) around indicator pills, valves, vessel level bars, and top navigation tabs, while
/// preserving neutral gray borders, crossing pipes/signal lines, solid badges (`PSD`, `R U T O`),
/// non-border colored pipes, and `Kind::Protect` regions.
#[cfg(test)]
pub fn remove_colored_borders(img: &mut RgbImage, page: &Page, _settings: &Settings) {
    let source = img.clone();
    classify_borders(&source, page, |x, y, after| img.put_pixel(x, y, Rgb(after)));
}

fn classify_borders(src: &RgbImage, page: &Page, mut replace: impl FnMut(u32, u32, [u8; 3])) {
    let (w, h) = (src.width() as usize, src.height() as usize);
    let scale = crate::cv::Scale::for_page(w, h, page);
    if w < 24 || h < 24 {
        return;
    }
    let protect_boxes = collect_protect_boxes(page);
    let explicit_keep: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Protect || (r.manual && !r.remove))
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();
    let kept_annotations: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Tag && r.manual && !r.remove)
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .collect();

    let mut sat_mask = vec![false; w * h];
    let mut hue_grid = vec![4u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let p = src.get_pixel(x as u32, y as u32).0;
            if sat(p) >= 22 {
                let idx = y * w + x;
                sat_mask[idx] = true;
                hue_grid[idx] = hue_bucket(p);
            }
        }
    }

    struct BorderComp {
        minx: usize,
        miny: usize,
        maxx: usize,
        maxy: usize,
        hue: u8,
        pts: Vec<(usize, usize)>,
        alive: bool,
    }

    let explicitly_kept = |component: &BorderComp| {
        let touches_ink = component
            .pts
            .iter()
            .any(|&(x, y)| is_protected_pixel(x, y, w, h, &explicit_keep));
        // A compact annotation's text and its enclosing highlight are one
        // reviewed Tag. Interior readout values/units do not own their frame.
        let annotation = kept_annotations.iter().any(|rect| {
            let (x0, y0, x1, y1) = rect.to_pixel_rect(w as u32, h as u32);
            let pad = scale.pixels(3.);
            x0 as usize + pad >= component.minx
                && y0 as usize + pad >= component.miny
                && x1 as usize <= component.maxx + pad + 1
                && y1 as usize <= component.maxy + pad + 1
                && (x1 - x0) as usize * 4 >= (component.maxx - component.minx + 1) * 3
                && (y1 - y0) as usize * 2 > component.maxy - component.miny
        });
        touches_ink || annotation
    };

    let mut comps: Vec<BorderComp> = Vec::new();
    // Keep a bounded set of tiny fragments for a later, frame-proved pass.
    // They cannot establish or merge a frame by themselves.
    let mut fragments = Vec::new();
    let mut fragment_points = 0usize;
    let mut vis = vec![false; w * h];
    let mut fill = crate::cv::components::FloodFill::default();
    for y0 in 0..h {
        for x0 in 0..w {
            let start = y0 * w + x0;
            if !sat_mask[start] || vis[start] {
                continue;
            }
            let seed_hue = hue_grid[start];
            let component = fill.take((w, h), (x0, y0), &mut vis, 2, |nx, ny, dx, dy| {
                let index = ny * w + nx;
                let hue = hue_grid[index];
                sat_mask[index]
                    && (hue == seed_hue
                        || (dx.abs() <= 1 && dy.abs() <= 1 && seed_hue <= 1 && hue <= 1))
            });
            let (minx, miny, maxx, maxy) = component.bounds;
            let pts = component.points;
            let substantial = pts.len() >= scale.area(18.);
            if substantial || fragment_points + pts.len() <= 65_536 {
                let component = BorderComp {
                    minx,
                    miny,
                    maxx,
                    maxy,
                    hue: seed_hue,
                    pts,
                    alive: true,
                };
                if substantial {
                    comps.push(component);
                } else {
                    fragment_points += component.pts.len();
                    fragments.push(component);
                }
            }
        }
    }

    let max_w = (w * 45 / 100).max(scale.pixels(320.));
    let max_h = (h * 45 / 100).max(scale.pixels(260.));
    let is_merge_candidate = |c: &BorderComp| -> bool {
        if !c.alive {
            return false;
        }
        let bw = c.maxx - c.minx + 1;
        let bh = c.maxy - c.miny + 1;
        if explicitly_kept(c) {
            return false;
        }
        if bw > max_w || bh > max_h || bw < scale.pixels(4.) {
            return false;
        }
        if bh < scale.pixels(4.) {
            // A second crossing can detach a thin middle run. It may
            // help join the sides, but never authorizes removal itself.
            return interrupted::between_signals(src, scale, [c.minx, c.miny, c.maxx, c.maxy]);
        }
        let fill = c.pts.len() as f32 / (bw * bh) as f32;
        if fill > 0.48 {
            return false;
        }
        let band = (bw.min(bh) / 5).clamp(scale.pixels(2.), scale.pixels(5.));
        let interior = c
            .pts
            .iter()
            .filter(|&&(px, py)| {
                px > c.minx + band && px + band < c.maxx && py > c.miny + band && py + band < c.maxy
            })
            .count() as f32
            / c.pts.len() as f32;
        interior <= 0.25
    };

    let mut cand_flag: Vec<bool> = comps.iter().map(is_merge_candidate).collect();
    loop {
        let mut active: Vec<usize> = (0..comps.len()).filter(|&i| cand_flag[i]).collect();
        active.sort_unstable_by_key(|&i| comps[i].minx);
        let mut merged_any = false;
        for pos_i in 0..active.len() {
            let i = active[pos_i];
            if !cand_flag[i] {
                continue;
            }
            for &j in active.iter().skip(pos_i + 1) {
                if !cand_flag[j] {
                    continue;
                }
                if comps[j].minx > comps[i].maxx + scale.pixels(3.) {
                    break;
                }
                if comps[i].hue != comps[j].hue {
                    continue;
                }
                let a = &comps[i];
                let b = &comps[j];
                if a.maxy + scale.pixels(3.) < b.miny || b.maxy + scale.pixels(3.) < a.miny {
                    continue;
                }
                let u_minx = a.minx.min(b.minx);
                let u_miny = a.miny.min(b.miny);
                let u_maxx = a.maxx.max(b.maxx);
                let u_maxy = a.maxy.max(b.maxy);
                if u_maxx - u_minx + 1 > max_w || u_maxy - u_miny + 1 > max_h {
                    continue;
                }
                let moved_pts = std::mem::take(&mut comps[j].pts);
                comps[j].alive = false;
                cand_flag[j] = false;
                comps[i].minx = u_minx;
                comps[i].miny = u_miny;
                comps[i].maxx = u_maxx;
                comps[i].maxy = u_maxy;
                comps[i].pts.extend(moved_pts);
                cand_flag[i] = is_merge_candidate(&comps[i]);
                merged_any = true;
                if !cand_flag[i] {
                    break;
                }
            }
        }
        if !merged_any {
            break;
        }
    }

    let mut border_mask = vec![false; w * h];
    let mut confirmed_frames = Vec::new();
    for c in &comps {
        if !c.alive || c.pts.len() < scale.area(35.) {
            continue;
        }
        if explicitly_kept(c) {
            continue;
        }
        let bw = c.maxx - c.minx + 1;
        let bh = c.maxy - c.miny + 1;
        // Compact tag highlights can be shorter than a readout pill. Require
        // both the recognized tag and a complete rectangular colored frame;
        // a small colored line or a process symbol alone is not a highlight.
        let tag_frame = page.regions.iter().any(|r| {
            r.kind == Kind::Tag
                && r.confidence.unwrap_or(0.) >= 0.85
                && r.rect.clipped_local(page.crop).is_some_and(|r| {
                    let (x0, y0, x1, y1) = r.to_pixel_rect(w as u32, h as u32);
                    let pad = scale.pixels(3.);
                    x0 as usize + pad >= c.minx
                        && y0 as usize + pad >= c.miny
                        && x1 as usize <= c.maxx + pad + 1
                        && y1 as usize <= c.maxy + pad + 1
                        && (x1 - x0) as usize * 4 >= bw * 3
                        && (y1 - y0) as usize * 2 >= bh
                })
        });
        if bw < scale.pixels(16.) || bh < scale.pixels(if tag_frame { 6. } else { 14. }) {
            continue;
        }
        let fill = c.pts.len() as f32 / (bw * bh) as f32;
        let band = (bw.min(bh) / 5).clamp(scale.pixels(3.), scale.pixels(5.));
        let mut top_seen = vec![false; bw];
        let mut bot_seen = vec![false; bw];
        let mut left_seen = vec![false; bh];
        let mut right_seen = vec![false; bh];
        let mut interior_cnt = 0usize;
        for &(px, py) in &c.pts {
            if py <= c.miny + band {
                top_seen[px - c.minx] = true;
            }
            if py >= c.maxy.saturating_sub(band) {
                bot_seen[px - c.minx] = true;
            }
            if px <= c.minx + band {
                left_seen[py - c.miny] = true;
            }
            if px >= c.maxx.saturating_sub(band) {
                right_seen[py - c.miny] = true;
            }
            if px > c.minx + band && px + band < c.maxx && py > c.miny + band && py + band < c.maxy
            {
                interior_cnt += 1;
            }
        }
        let top_cols = top_seen.iter().filter(|&&v| v).count() as f32 / bw as f32;
        let bot_cols = bot_seen.iter().filter(|&&v| v).count() as f32 / bw as f32;
        let left_rows = left_seen.iter().filter(|&&v| v).count() as f32 / bh as f32;
        let right_rows = right_seen.iter().filter(|&&v| v).count() as f32 / bh as f32;
        let interior = interior_cnt as f32 / c.pts.len() as f32;

        let fill_cap = if tag_frame {
            0.6
        } else if bh <= scale.pixels(22.) {
            0.48
        } else {
            0.36
        };
        let closed_rect = bw <= max_w
            && bh <= max_h
            && fill <= fill_cap
            && interior <= 0.22
            && top_cols >= 0.68
            && bot_cols >= 0.68
            && left_rows >= 0.52
            && right_rows >= 0.52
            && (left_rows.max(right_rows) >= 0.65 || left_rows.min(right_rows) >= 0.55);
        let three_side_pill = bw <= max_w
            && bh <= (h * 55 / 1000).max(scale.pixels(55.))
            && bw >= bh * 2
            && fill <= 0.34
            && interior <= 0.22
            && top_cols >= 0.85
            && bot_cols >= 0.85
            && left_rows.max(right_rows) >= 0.80;
        let top_tab = c.miny < (h * 8 / 100).max(scale.pixels(60.))
            && bh <= (h * 55 / 1000).max(scale.pixels(55.))
            && fill <= 0.30
            && interior <= 0.22
            && top_cols >= 0.85
            && left_rows >= 0.85
            && right_rows >= 0.85;

        let readout = page
            .regions
            .iter()
            .filter(|r| matches!(r.kind, Kind::Value | Kind::Unit))
            .any(|r| {
                let local = r.rect.local(page.crop);
                let x = (local.x + local.w / 2.) * w as f32;
                let y = (local.y + local.h / 2.) * h as f32;
                x > c.minx as f32 && x < c.maxx as f32 && y > c.miny as f32 && y < c.maxy as f32
            });
        let partial_readout = readout
            && bw <= max_w
            && bh <= max_h
            && fill <= 0.34
            && interior <= 0.22
            && top_cols.min(bot_cols) >= 0.55
            && top_cols.max(bot_cols) >= 0.9
            && left_rows >= 0.65
            && right_rows >= 0.65;
        if closed_rect || three_side_pill || top_tab || partial_readout {
            confirmed_frames.push((c.minx, c.miny, c.maxx, c.maxy, c.hue, band));
            for &(px, py) in &c.pts {
                if !is_protected_pixel(px, py, w, h, &protect_boxes) {
                    border_mask[py * w + px] = true;
                }
            }
        }
    }

    // Experion may draw an amber alarm frame underneath a magenta selection
    // frame. Only its lower edge and two short corner stubs remain visible.
    // Require a closed frame, a pump tag above it and direct contact. A
    // parallel signal or a stroke extending past either side is not its rim.
    for &(x0, y0, x1, y1, _, _) in &confirmed_frames {
        let width = x1 - x0 + 1;
        let height = y1 - y0 + 1;
        if width < 24 || height < 16 || width < height || width > height * 2 {
            continue;
        }
        let magenta = |x: usize, y: usize| {
            let [r, g, b] = src.get_pixel(x as u32, y as u32).0;
            r.min(b) > g.saturating_add(90) && border_mask[y * w + x]
        };
        if !(x0..=x1).all(|x| magenta(x, y0) && magenta(x, y1))
            || ![x0, x1]
                .into_iter()
                .all(|x| (y0..=y1).filter(|&y| magenta(x, y)).count() * 4 >= height * 3)
        {
            continue;
        }
        let amber = |x: usize, y: usize| {
            let [r, g, b] = src.get_pixel(x as u32, y as u32).0;
            r > 160 && g > 130 && b < 95
        };
        // Warning triangles have already been removed at this stage.
        let pump = page.regions.iter().any(|r| {
            r.kind == Kind::Tag
                && PumpContext::AmberBorder.matches(r.text.trim())
                && r.rect.clipped_local(page.crop).is_some_and(|rect| {
                    let (l, _, right, bottom) = rect.to_pixel_rect(w as u32, h as u32);
                    let center = (l + right) as usize / 2;
                    (x0..=x1).contains(&center) && (bottom as usize).abs_diff(y0) <= height / 3
                })
        });
        if !pump {
            continue;
        }
        for c in comps
            .iter()
            .chain(&fragments)
            .filter(|c| c.alive && c.hue == 1)
        {
            if c.miny != y1 + 1
                || c.maxy - y1 > height / 16
                || c.minx <= x0
                || c.maxx >= x1
                || (c.maxx - c.minx + 1) * 4 < width * 3
                || (c.minx - x0).abs_diff(x1 - c.maxx) > width / 16
                || c.pts.len() < width
                || explicitly_kept(c)
                || c.pts
                    .iter()
                    .any(|&(x, y)| !amber(x, y) || is_protected_pixel(x, y, w, h, &protect_boxes))
            {
                continue;
            }
            for &(x, y) in &c.pts {
                border_mask[y * w + x] = true;
            }
        }
    }

    // A neutral signal crossing the rim can split a short colored segment
    // from an otherwise proven frame. Its matching hue, containment and rim
    // alignment are additional proof; a free colored line cannot qualify.
    for c in comps
        .iter()
        .chain(&fragments)
        .filter(|c| c.alive && !c.pts.is_empty())
    {
        if explicitly_kept(c) {
            continue;
        }
        let belongs_to_frame = confirmed_frames.iter().any(|&(x0, y0, x1, y1, hue, band)| {
            let tiny_corner = c.maxx - c.minx < scale.pixels(3.)
                && c.maxy - c.miny < scale.pixels(3.)
                && c.pts.iter().any(|&(x, y)| {
                    (y.saturating_sub(1)..=(y + 1).min(h - 1)).any(|yy| {
                        (x.saturating_sub(1)..=(x + 1).min(w - 1))
                            .any(|xx| border_mask[yy * w + xx] && hue_grid[yy * w + xx] == hue)
                    })
                });
            (c.hue == hue || tiny_corner)
                && c.minx >= x0
                && c.miny >= y0
                && c.maxx <= x1
                && c.maxy <= y1
                && c.pts.iter().all(|&(x, y)| {
                    x <= x0 + band || x + band >= x1 || y <= y0 + band || y + band >= y1
                })
        });
        if belongs_to_frame {
            for &(x, y) in &c.pts {
                if !is_protected_pixel(x, y, w, h, &protect_boxes) {
                    border_mask[y * w + x] = true;
                }
            }
        }
    }

    if !border_mask.iter().any(|&v| v) {
        return;
    }

    // 1-px anti-aliasing halo dilation around confirmed border pixels.
    let base_mask = border_mask.clone();
    for y in 0..h {
        for x in 0..w {
            if !base_mask[y * w + x] {
                continue;
            }
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                        let (ux, uy) = (nx as usize, ny as usize);
                        let nidx = uy * w + ux;
                        if !border_mask[nidx]
                            && !is_protected_pixel(ux, uy, w, h, &protect_boxes)
                            && sat(src.get_pixel(ux as u32, uy as u32).0) >= 10
                        {
                            border_mask[nidx] = true;
                        }
                    }
                }
            }
        }
    }

    reserve_unit_strokes(src, page, &mut border_mask);

    // Coarse dominant background luma so parallel dark lines never bleed into erased borders.
    let mut bg_lums = Vec::new();
    let mut sy = 0usize;
    while sy < h {
        let mut sx = 0usize;
        while sx < w {
            let p = src.get_pixel(sx as u32, sy as u32).0;
            if sat(p) < 22 {
                bg_lums.push(luma(p));
            }
            sx += 4;
        }
        sy += 4;
    }
    let dom_lum = if bg_lums.is_empty() {
        luma(crate::pixel_ops::dominant(src))
    } else {
        bg_lums.sort_unstable();
        bg_lums[bg_lums.len() / 2]
    };

    let find_clean =
        |x: usize, y: usize, dx: i32, dy: i32, max_step: usize| -> Option<(usize, [u8; 3])> {
            for step in 1..=max_step {
                let nx = x as i32 + dx * step as i32;
                let ny = y as i32 + dy * step as i32;
                if nx < 0 || ny < 0 || (nx as usize) >= w || (ny as usize) >= h {
                    break;
                }
                let (ux, uy) = (nx as usize, ny as usize);
                if !border_mask[uy * w + ux] {
                    let p = src.get_pixel(ux as u32, uy as u32).0;
                    if sat(p) < 22 {
                        return Some((step, p));
                    }
                }
            }
            None
        };

    let blend_pair = |a: (usize, [u8; 3]), b: (usize, [u8; 3])| -> [u8; 3] {
        let la = luma(a.1);
        let lb = luma(b.1);
        if la.abs_diff(lb) <= 35 {
            let denom = (a.0 + b.0) as f32;
            [
                ((b.0 as f32 * a.1[0] as f32 + a.0 as f32 * b.1[0] as f32) / denom)
                    .round()
                    .clamp(0., 255.) as u8,
                ((b.0 as f32 * a.1[1] as f32 + a.0 as f32 * b.1[1] as f32) / denom)
                    .round()
                    .clamp(0., 255.) as u8,
                ((b.0 as f32 * a.1[2] as f32 + a.0 as f32 * b.1[2] as f32) / denom)
                    .round()
                    .clamp(0., 255.) as u8,
            ]
        } else if la.abs_diff(dom_lum) <= lb.abs_diff(dom_lum) {
            a.1
        } else {
            b.1
        }
    };

    for y in 0..h {
        for x in 0..w {
            if !border_mask[y * w + x] {
                continue;
            }
            if let Some(ink) = underlying_rule(src, &border_mask, x, y) {
                replace(x as u32, y as u32, ink);
                continue;
            }
            let mut h_run = 1usize;
            for step in 1..=scale.pixels(4.) {
                if x >= step && border_mask[y * w + (x - step)] {
                    h_run += 1;
                } else {
                    break;
                }
            }
            for step in 1..=scale.pixels(4.) {
                if x + step < w && border_mask[y * w + (x + step)] {
                    h_run += 1;
                } else {
                    break;
                }
            }
            let mut v_run = 1usize;
            for step in 1..=scale.pixels(4.) {
                if y >= step && border_mask[(y - step) * w + x] {
                    v_run += 1;
                } else {
                    break;
                }
            }
            for step in 1..=scale.pixels(4.) {
                if y + step < h && border_mask[(y + step) * w + x] {
                    v_run += 1;
                } else {
                    break;
                }
            }

            let mut out_px = None;
            if v_run <= scale.pixels(6.) && h_run > v_run + 1 {
                if let (Some(up), Some(down)) = (
                    find_clean(x, y, 0, -1, scale.pixels(6.)),
                    find_clean(x, y, 0, 1, scale.pixels(6.)),
                ) {
                    out_px = Some(blend_pair(up, down));
                }
            } else if h_run <= scale.pixels(6.) && v_run > h_run + 1 {
                if let (Some(left), Some(right)) = (
                    find_clean(x, y, -1, 0, scale.pixels(6.)),
                    find_clean(x, y, 1, 0, scale.pixels(6.)),
                ) {
                    out_px = Some(blend_pair(left, right));
                }
            }

            let final_rgb = if let Some(px) = out_px {
                px
            } else {
                let mut ch = [Vec::new(), Vec::new(), Vec::new()];
                for rad in [scale.pixels(2.) as i32, scale.pixels(4.) as i32] {
                    for dy in -rad..=rad {
                        for dx in -rad..=rad {
                            let nx = x as i32 + dx;
                            let ny = y as i32 + dy;
                            if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                                let (ux, uy) = (nx as usize, ny as usize);
                                if !border_mask[uy * w + ux] {
                                    let p = src.get_pixel(ux as u32, uy as u32).0;
                                    if sat(p) < 22 {
                                        for c in 0..3 {
                                            ch[c].push(p[c]);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if !ch[0].is_empty() {
                        break;
                    }
                }
                if ch[0].is_empty() {
                    [dom_lum; 3]
                } else {
                    for v in &mut ch {
                        v.sort_unstable();
                    }
                    [
                        ch[0][ch[0].len() / 2],
                        ch[1][ch[1].len() / 2],
                        ch[2][ch[2].len() / 2],
                    ]
                }
            };
            replace(x as u32, y as u32, final_rgb);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sparse_capture_matches_full_raster_diff_including_pixel_order() {
        let source = two_readout_frames();
        let page = Page::new(
            0,
            "border".into(),
            crate::model::Source::Image("unused".into()),
        );
        let settings = Settings::default();
        let mut cleaned = source.clone();
        remove_colored_borders(&mut cleaned, &page, &settings);
        let expected: Vec<_> = source
            .enumerate_pixels()
            .filter_map(|(x, y, before)| {
                let after = cleaned.get_pixel(x, y).0;
                (before.0 != after && sat(before.0) >= 10).then_some((x, y, after))
            })
            .collect();
        let reference = Reference::capture(&source, &page, &settings);
        assert!(!expected.is_empty());
        assert_eq!(reference.pixels, expected);
        let mut replay = source.clone();
        reference.apply(&mut replay, &page);
        assert_eq!(replay, cleaned);
    }

    #[test]
    fn scan_status_border_crossing_a_rule_keeps_only_source_proved_ink() {
        let mut source = RgbImage::from_pixel(1000, 600, Rgb([192; 3]));
        for x in 20..300 {
            source.put_pixel(x, 100, Rgb([0; 3]));
        }
        for x in 100..141 {
            for y in 100..125 {
                if x == 100 || x == 140 || y == 100 || y == 124 {
                    source.put_pixel(x, y, Rgb([0, 180, 190]));
                }
            }
        }
        let page = Page::new(
            0,
            "grid".into(),
            crate::model::Source::Image("grid.png".into()),
        );
        let clean = |source: &RgbImage| {
            let mut img = source.clone();
            Reference::capture(source, &page, &Settings::default()).apply(&mut img, &page);
            img
        };
        let result = clean(&source);
        assert_eq!(result.get_pixel(124, 100).0, [0; 3]);
        assert_eq!(result.get_pixel(124, 99).0, [192; 3]);
        let vertical = image::imageops::rotate90(&source);
        assert_eq!(clean(&vertical).get_pixel(499, 124).0, [0; 3]);
        let mut no_lead = source.clone();
        no_lead.put_pixel(145, 100, Rgb([192; 3]));
        assert_ne!(clean(&no_lead).get_pixel(124, 100).0, [0; 3]);
        source.put_pixel(126, 100, Rgb([192; 3]));
        let open = clean(&source);
        assert_eq!(open.get_pixel(126, 100).0, [192; 3]);
        assert_ne!(open.get_pixel(124, 100).0, [0; 3]);
    }

    fn two_readout_frames() -> RgbImage {
        let mut image = RgbImage::from_pixel(640, 320, Rgb([192; 3]));
        for left in [100, 350] {
            for y in 100..=150 {
                for x in left..=left + 200 {
                    let border = y == 100 || y == 150 || x == left || x == left + 200;
                    image.put_pixel(x, y, Rgb(if border { [0, 180, 190] } else { [221; 3] }));
                }
            }
            for x in left + 3..left + 198 {
                image.put_pixel(x, 103, Rgb([153; 3]));
                image.put_pixel(x, 147, Rgb([153; 3]));
            }
            for y in 115..135 {
                image.put_pixel(left + 60, y, Rgb([20; 3]));
            }
        }
        image
    }

    fn kept_region(kind: Kind, rect: BoxN) -> crate::model::Region {
        let mut region = crate::model::Region {
            text: if kind == Kind::Unit { "Barg" } else { "0" }.into(),
            kind,
            rect,
            manual: false,
            remove: false,
            numeric_only: kind == Kind::Value,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        };
        region.choose(crate::model::ReviewChoice::Keep);
        region
    }

    #[test]
    #[ignore = "requires an archived inspection with native stages and a retained unit UID"]
    fn archived_unit_after_alarm_cleanup() -> anyhow::Result<()> {
        let dir = std::path::PathBuf::from(std::env::var_os("HMI_BORDER_ARCHIVE").unwrap());
        let uid = std::env::var("HMI_BORDER_UNIT")?.parse::<u64>()?;
        let report: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("quality.json"))?)?;
        let g: crate::image_geometry::ImageGeometry =
            serde_json::from_value(report["geometry"].clone())?;
        let (x, y, w, h) = g.crop;
        let (sw, sh) = g.source_size;
        let file = dir.join("stage-capturing-audit.png");
        let mut img = image::open(&file)?.into_rgb8();
        assert_eq!(img.dimensions(), (w, h));
        let mut page = Page::new(0, "archive".into(), crate::model::Source::Image(file));
        page.crop = BoxN {
            x: x as f32 / sw as f32,
            y: y as f32 / sh as f32,
            w: w as f32 / sw as f32,
            h: h as f32 / sh as f32,
        };
        page.regions = serde_json::from_value(report["regions"].clone())?;
        let unit = page.regions.iter().find(|u| u.uid == uid).unwrap();
        assert!(unit.kind == Kind::Unit && !unit.remove);
        let (l, t, r, b) = unit
            .rect
            .clipped_local(page.crop)
            .unwrap()
            .to_pixel_rect(w, h);
        let source = image::imageops::crop_imm(&img, l, t, r - l, b - t).to_image();
        remove_colored_borders(&mut img, &page, &Settings::default());
        let changed = source
            .enumerate_pixels()
            .filter(|(i, j, p)| *p != img.get_pixel(l + i, t + j))
            .count();
        assert_eq!(changed, 0, "{} ({l}, {t}, {r}, {b})", unit.text);
        Ok(())
    }

    #[test]
    fn subpixel_unit_keeps_an_internal_two_colour_stroke_only() {
        let mut img = RgbImage::from_pixel(100, 60, Rgb([221; 3]));
        let mut page = Page::new(
            0,
            "lettering".into(),
            crate::model::Source::Image("unused".into()),
        );
        let mut unit = kept_region(
            Kind::Unit,
            BoxN {
                x: 0.1,
                y: 0.2,
                w: 0.8,
                h: 0.6,
            },
        );
        unit.confidence = Some(0.89);
        unit.independently_confirmed = false;
        page.regions.push(unit);
        for x in [15, 34, 51, 68, 78] {
            for y in 15..45 {
                img.put_pixel(x, y, Rgb([86, 0, 45]));
                img.put_pixel(x + 1, y, Rgb([45, 45, 122]));
            }
        }
        let mut mask = vec![false; 100 * 60];
        for y in 20..40 {
            mask[y * 100 + 68..y * 100 + 70].fill(true);
        }
        mask[12 * 100..13 * 100].fill(true);
        let mut protected = mask.clone();
        reserve_unit_strokes(&img, &page, &mut protected);
        assert!(protected[12 * 100..13 * 100].iter().all(|v| *v));
        assert!(!protected[13 * 100..].iter().any(|v| *v));

        let mut crossing = mask.clone();
        crossing[20 * 100..20 * 100 + 69].fill(true);
        let original = crossing.clone();
        reserve_unit_strokes(&img, &page, &mut crossing);
        assert_eq!(crossing, original);
        for fill in [[45, 45, 122], [255, 0, 0]] {
            for y in 20..40 {
                img.put_pixel(68, y, Rgb(fill));
            }
            let mut alarm = mask.clone();
            reserve_unit_strokes(&img, &page, &mut alarm);
            assert_eq!(alarm, mask);
        }
    }

    #[test]
    fn subpixel_percent_keeps_both_loops_and_slash_without_keeping_a_border() {
        let mut src = RgbImage::from_pixel(160, 120, Rgb([221; 3]));
        let mut page = Page::new(
            0,
            "subpixels".into(),
            crate::model::Source::Image("unused".into()),
        );
        let mut unit = kept_region(
            Kind::Unit,
            BoxN {
                x: 40. / 160.,
                y: 30. / 120.,
                w: 40. / 160.,
                h: 50. / 120.,
            },
        );
        unit.text = "%".into();
        unit.manual = false;
        page.regions.push(unit);
        for j in 0..30 {
            for i in 0..30 {
                let ring = |x, y| {
                    (x..x + 12).contains(&i)
                        && (y..y + 13).contains(&j)
                        && !((x + 3..x + 9).contains(&i) && (y + 3..y + 10).contains(&j))
                };
                if ring(0, 0) || ring(18, 17) || (24..27).contains(&(i + j * 3 / 5)) {
                    src.put_pixel(
                        45 + i,
                        40 + j,
                        Rgb(if i % 2 == 0 {
                            [122, 45, 0]
                        } else {
                            [0, 45, 122]
                        }),
                    );
                }
            }
        }
        let reserve = |src: &RgbImage| {
            let mut mask = vec![true; 160 * 120];
            reserve_unit_strokes(src, &page, &mut mask);
            mask
        };
        let mask = reserve(&src);
        assert_eq!(mask.iter().filter(|&&v| !v).count(), 30 * 30);
        for (x, y) in [(45, 47), (60, 55), (74, 62)] {
            assert!(!mask[y * 160 + x]);
        }
        assert!(mask[39 * 160 + 60] && mask[55 * 160 + 75]);
        // A single-hue mark or a missing slash is not a subpixel unit.
        let mut single = src.clone();
        for p in single.pixels_mut() {
            if p.0 != [221; 3] {
                *p = Rgb([0, 45, 122]);
            }
        }
        assert!(reserve(&single).into_iter().all(|v| v));
        for i in 45..75 {
            src.put_pixel(i, 55, Rgb([221; 3]));
        }
        assert!(reserve(&src).into_iter().all(|v| v));
    }

    #[test]
    fn subpixel_hour_keeps_the_stem_and_shoulder_but_not_an_alarm_frame() {
        let mut src = RgbImage::from_pixel(160, 120, Rgb([221; 3]));
        let mut page = Page::new(
            0,
            "unit".into(),
            crate::model::Source::Image("unused".into()),
        );
        let mut unit = kept_region(
            Kind::Unit,
            BoxN {
                x: 20. / 160.,
                y: 30. / 120.,
                w: 88. / 160.,
                h: 50. / 120.,
            },
        );
        unit.text = "m3/h".into();
        page.regions.push(unit);
        for j in 0..30 {
            for i in 0..76 {
                let slash = (45..49).contains(&(i + j / 3));
                let letter = (59..62).contains(&i)
                    || ((59..73).contains(&i) && (8..11).contains(&j))
                    || (i >= 73 && j >= 11);
                if i < 4 || slash || letter {
                    src.put_pixel(
                        25 + i,
                        40 + j,
                        Rgb(if i % 2 == 0 {
                            [122, 45, 0]
                        } else {
                            [0, 45, 122]
                        }),
                    );
                }
            }
        }
        for i in 10..135 {
            src.put_pixel(i, 32, Rgb([255, 198, 39]));
        }
        let reserve = |image: &RgbImage, page: &Page| {
            let mut mask = vec![true; 160 * 120];
            reserve_unit_strokes(image, page, &mut mask);
            mask
        };
        let mask = reserve(&src, &page);
        for (i, j) in [(84, 41), (86, 64), (94, 49), (100, 65)] {
            assert!(!mask[j * 160 + i]);
        }
        assert!(mask[32 * 160 + 85] && mask[60 * 160 + 50] && mask[53 * 160 + 104]);
        let mut no_shoulder = src.clone();
        for j in 48..51 {
            no_shoulder.put_pixel(93, j, Rgb([221; 3]));
        }
        assert!(reserve(&no_shoulder, &page).into_iter().all(|v| v));
        let mut no_leg = src.clone();
        for i in 98..101 {
            no_leg.put_pixel(i, 64, Rgb([221; 3]));
        }
        assert!(reserve(&no_leg, &page).into_iter().all(|v| v));
        page.regions[0].independently_confirmed = false;
        assert!(reserve(&src, &page).into_iter().all(|v| v));
        page.regions[0].independently_confirmed = true;
        page.regions[0].text = "m3/hr".into();
        assert!(reserve(&src, &page).into_iter().all(|v| v));
    }

    #[test]
    fn source_reference_removes_a_frame_even_if_text_cleanup_breaks_its_outline() {
        let source = two_readout_frames();
        let page = Page::new(
            0,
            "source border".into(),
            crate::model::Source::Image("unused".into()),
        );
        let reference = Reference::capture(&source, &page, &Settings::default());
        let mut damaged = source.clone();
        for x in 145..265 {
            damaged.put_pixel(x, 150, Rgb([192; 3]));
        }
        let mut late_detection = damaged.clone();
        remove_colored_borders(&mut late_detection, &page, &Settings::default());
        assert!(
            late_detection.pixels().any(|pixel| sat(pixel.0) >= 22),
            "A broken outline must not gain an unproved generic classification"
        );
        reference.apply(&mut damaged, &page);
        assert!(!damaged.pixels().any(|pixel| sat(pixel.0) >= 22));
        for x in 103..298 {
            assert_eq!(damaged.get_pixel(x, 103), source.get_pixel(x, 103));
            assert_eq!(damaged.get_pixel(x, 147), source.get_pixel(x, 147));
        }
        assert_eq!(damaged.get_pixel(160, 120), source.get_pixel(160, 120));
    }

    #[test]
    fn amber_underlay_needs_a_proved_pump_frame_and_stops_at_its_edges() {
        let mut source = RgbImage::from_pixel(1280, 720, Rgb([192; 3]));
        let mut page = Page::new(
            0,
            "pump".into(),
            crate::model::Source::Image("unused".into()),
        );
        let mut tag = kept_region(
            Kind::Tag,
            BoxN {
                x: 300. / 1280.,
                y: 175. / 720.,
                w: 80. / 1280.,
                h: 18. / 720.,
            },
        );
        tag.text = "PBE-1234B".into();
        tag.manual = false;
        for y in 200..260 {
            for x in 300..380 {
                if !(303..377).contains(&x) || !(203..257).contains(&y) {
                    source.put_pixel(x, y, Rgb([255, 0, 255]));
                }
            }
        }
        for x in 305..375 {
            for y in [260, 261, 270, 271] {
                source.put_pixel(x, y, Rgb([255, 198, 39]));
            }
        }
        let clean = |page: &Page| {
            let mut out = source.clone();
            remove_colored_borders(&mut out, page, &Settings::default());
            out
        };
        assert_eq!(clean(&page).get_pixel(340, 261), source.get_pixel(340, 261));
        page.regions.push(tag);
        let out = clean(&page);
        assert_eq!(out.get_pixel(340, 261).0, [192; 3]);
        assert_eq!(out.get_pixel(340, 270), source.get_pixel(340, 270));
        page.regions.push(kept_region(
            Kind::Protect,
            BoxN {
                x: 322. / 1280.,
                y: 259. / 720.,
                w: 10. / 1280.,
                h: 5. / 720.,
            },
        ));
        assert_eq!(clean(&page).get_pixel(327, 261), source.get_pixel(327, 261));
    }

    #[test]
    fn a_detached_fragment_on_a_proven_frame_is_removed_but_free_color_is_preserved() {
        let mut source = two_readout_frames();
        // Split a thin fragment away from the bottom rim without destroying
        // the proven three-sided rectangular highlight around the readout.
        for x in 130..185 {
            source.put_pixel(x, 150, Rgb([192; 3]));
        }
        for x in 140..175 {
            source.put_pixel(x, 149, Rgb([0, 180, 190]));
        }
        for y in 240..246 {
            for x in 50..56 {
                source.put_pixel(x, y, Rgb([0, 180, 190]));
            }
        }
        let mut page = Page::new(
            0,
            "detached rim".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions.push(kept_region(
            Kind::Unit,
            BoxN {
                x: 230. / 640.,
                y: 115. / 320.,
                w: 40. / 640.,
                h: 20. / 320.,
            },
        ));
        let mut cleaned = source.clone();
        Reference::capture(&source, &page, &Settings::default()).apply(&mut cleaned, &page);
        assert!((140..175).all(|x| sat(cleaned.get_pixel(x, 149).0) < 10));
        assert_eq!(cleaned.get_pixel(52, 242), source.get_pixel(52, 242));
    }

    #[test]
    fn a_tiny_different_color_corner_needs_contact_with_a_proven_frame() {
        let mut source = two_readout_frames();
        for y in 101..104 {
            for x in 101..104 {
                source.put_pixel(x, y, Rgb([235, 25, 25]));
            }
        }
        for (x, y) in [(190, 120), (80, 80)] {
            source.put_pixel(x, y, Rgb([235, 25, 25]));
        }
        let mut page = Page::new(
            0,
            "mixed corner".into(),
            crate::model::Source::Image("unused".into()),
        );
        let mut cleaned = source.clone();
        Reference::capture(&source, &page, &Settings::default()).apply(&mut cleaned, &page);
        for y in 101..104 {
            for x in 101..104 {
                assert!(sat(cleaned.get_pixel(x, y).0) < 10, "corner {x},{y}");
            }
        }
        for (x, y) in [(190, 120), (80, 80)] {
            assert_eq!(cleaned.get_pixel(x, y), source.get_pixel(x, y));
        }
        page.regions.push(kept_region(
            Kind::Protect,
            BoxN {
                x: 100. / 640.,
                y: 100. / 320.,
                w: 6. / 640.,
                h: 6. / 320.,
            },
        ));
        let mut protected = source.clone();
        Reference::capture(&source, &page, &Settings::default()).apply(&mut protected, &page);
        assert_eq!(protected.get_pixel(102, 102), source.get_pixel(102, 102));
    }

    #[test]
    fn source_reference_rechecks_explicit_protection_before_applying() {
        let source = two_readout_frames();
        let mut page = Page::new(
            0,
            "protected border".into(),
            crate::model::Source::Image("unused".into()),
        );
        let reference = Reference::capture(&source, &page, &Settings::default());
        page.regions.push(kept_region(
            Kind::Protect,
            BoxN {
                x: 98. / 640.,
                y: 98. / 320.,
                w: 8. / 640.,
                h: 8. / 320.,
            },
        ));
        let mut after = source.clone();
        reference.apply(&mut after, &page);
        for y in 98..106 {
            for x in 98..106 {
                assert_eq!(after.get_pixel(x, y), source.get_pixel(x, y));
            }
        }
        assert!(after
            .get_pixel(350, 100)
            .0
            .iter()
            .all(|&channel| channel >= 180));
    }

    #[test]
    fn kept_value_or_unit_inside_a_field_does_not_keep_its_colored_frame() {
        for kind in [Kind::Value, Kind::Unit] {
            let original = two_readout_frames();
            let mut image = original.clone();
            let mut page = Page::new(
                0,
                "interior keep".into(),
                crate::model::Source::Image("unused".into()),
            );
            page.regions.push(kept_region(
                kind,
                BoxN {
                    x: 150. / 640.,
                    y: 115. / 320.,
                    w: 80. / 640.,
                    h: 25. / 320.,
                },
            ));
            remove_colored_borders(&mut image, &page, &Settings::default());
            assert!(
                !image.pixels().any(|pixel| sat(pixel.0) >= 22),
                "Interior {kind:?} Keep must not own a surrounding frame"
            );
            for y in 115..140 {
                for x in 150..230 {
                    assert_eq!(image.get_pixel(x, y), original.get_pixel(x, y));
                }
            }
            for x in 103..298 {
                assert_eq!(image.get_pixel(x, 103).0, [153; 3]);
                assert_eq!(image.get_pixel(x, 147).0, [153; 3]);
            }
        }
    }

    #[test]
    fn explicit_contact_with_colored_ink_keeps_that_complete_component_only() {
        for kind in [Kind::Protect, Kind::Value, Kind::Unit] {
            let original = two_readout_frames();
            let mut image = original.clone();
            let mut page = Page::new(
                0,
                "frame keep".into(),
                crate::model::Source::Image("unused".into()),
            );
            page.regions.push(kept_region(
                kind,
                BoxN {
                    x: 99. / 640.,
                    y: 112. / 320.,
                    w: 4. / 640.,
                    h: 20. / 320.,
                },
            ));
            remove_colored_borders(&mut image, &page, &Settings::default());
            for y in 99..152 {
                for x in 99..302 {
                    assert_eq!(
                        image.get_pixel(x, y),
                        original.get_pixel(x, y),
                        "The contacted frame remains one protected component"
                    );
                }
            }
            for y in 100..=150 {
                for x in 350..=550 {
                    assert_eq!(
                        sat(image.get_pixel(x, y).0),
                        0,
                        "A neighboring frame is independently removable"
                    );
                }
            }
        }
    }

    #[test]
    fn compact_cyan_tag_outline_is_removed_without_losing_black_letters_or_colored_pipes() {
        let mut image = RgbImage::from_pixel(800, 400, Rgb([192; 3]));
        for y in 80..=92 {
            for x in 100..=170 {
                if y == 80 || y == 92 || x == 100 || x == 170 {
                    image.put_pixel(x, y, Rgb([0, 170, 185]));
                }
            }
        }
        for y in 83..90 {
            for x in [106, 113, 120, 127, 134, 141, 148, 155, 162] {
                image.put_pixel(x, y, Rgb([20; 3]));
            }
        }
        for x in 400..520 {
            image.put_pixel(x, 200, Rgb([0, 170, 185]));
        }
        let mut page = Page::new(
            0,
            "small tag".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions.push(crate::model::Region {
            text: "HPL-1001A".into(),
            kind: Kind::Tag,
            rect: BoxN {
                x: 102. / 800.,
                y: 81. / 400.,
                w: 67. / 800.,
                h: 10. / 400.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
        let original = image.clone();
        remove_colored_borders(&mut image, &page, &Settings::default());
        for y in 80..=92 {
            for x in 100..=170 {
                assert_eq!(sat(image.get_pixel(x, y).0), 0, "cyan residue {x},{y}");
                if original.get_pixel(x, y).0 == [20; 3] {
                    assert_eq!(image.get_pixel(x, y), original.get_pixel(x, y));
                }
            }
        }
        for x in 400..520 {
            assert_eq!(image.get_pixel(x, 200), original.get_pixel(x, 200));
        }
        page.regions[0].choose(crate::model::ReviewChoice::Keep);
        let mut kept = original.clone();
        remove_colored_borders(&mut kept, &page, &Settings::default());
        assert!(
            kept == original,
            "Manual keep must retain the complete annotation frame"
        );
    }
    #[test]
    fn interrupted_readout_border_requires_field_context_and_keeps_a_crossing_pipe() {
        let mut source = RgbImage::from_pixel(640, 320, Rgb([192; 3]));
        for y in 100..=140 {
            for x in 100..=280 {
                if y == 100 || (y == 140 && x < 220) || x == 100 || x == 280 {
                    source.put_pixel(x, y, Rgb([0, 180, 190]));
                }
            }
        }
        for x in 60..320 {
            source.put_pixel(x, 120, Rgb([50; 3]));
        }
        let mut page = Page::new(
            0,
            "field".into(),
            crate::model::Source::Image("unused".into()),
        );
        let mut no_context = source.clone();
        remove_colored_borders(&mut no_context, &page, &Settings::default());
        assert_eq!(no_context, source);
        page.regions.push(crate::model::Region {
            text: "bar".into(),
            kind: Kind::Unit,
            rect: BoxN {
                x: 160. / 640.,
                y: 105. / 320.,
                w: 40. / 640.,
                h: 25. / 320.,
            },
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(1.),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        });
        remove_colored_borders(&mut source, &page, &Settings::default());
        assert!(!source.pixels().any(|p| sat(p.0) > 22));
        for x in 60..320 {
            assert_eq!(source.get_pixel(x, 120).0, [50; 3]);
        }
    }
}

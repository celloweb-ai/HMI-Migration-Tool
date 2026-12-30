use super::*;
use image::Rgb;
use std::collections::VecDeque;

#[cfg_attr(test, derive(Clone))]
pub(super) struct Candidate {
    pub bounds: [u32; 4],
    pub core: Vec<u16>,
    pub editable: Vec<u16>,
    pub fill: [u8; 3],
}

fn neutral(pixel: &[u8]) -> bool {
    let low = *pixel.iter().min().unwrap_or(&0);
    let high = *pixel.iter().max().unwrap_or(&255);
    low >= 75 && high <= 188 && high - low <= 18
}

pub(super) fn protect_text(
    mask: &mut GrayImage,
    page: &crate::model::Page,
    geometry: &crate::image_geometry::ImageGeometry,
) -> Result<()> {
    let (sw, sh) = geometry.source_size;
    let (cx, cy, _, _) = geometry.crop;
    let mut rectangles: Vec<_> = page
        .regions
        .iter()
        .filter(|r| !r.text.trim().is_empty())
        .map(|r| r.rect)
        .collect();
    // prepare_canvas can center the heading before this stage. Its destination
    // must remain protected even if OCR missed the heading or its faint ink.
    if let Some((title, dx)) = geometry.title_relocation {
        rectangles.push(title);
        rectangles.push(crate::model::BoxN {
            x: title.x + dx,
            ..title
        });
    }
    for r in rectangles {
        ensure!(r.valid(), "Limites de texto inválidos para preenchimentos");
        // f64 also matches the serialized OCR coordinates used by the research controller.
        let x0 = ((f64::from(r.x) * f64::from(sw)).floor() - f64::from(cx) - 1.).max(0.) as u32;
        let y0 = ((f64::from(r.y) * f64::from(sh)).floor() - f64::from(cy) - 1.).max(0.) as u32;
        let x1 = (((f64::from(r.x) + f64::from(r.w)) * f64::from(sw)).ceil() - f64::from(cx) + 1.)
            .max(0.) as u32;
        let y1 = (((f64::from(r.y) + f64::from(r.h)) * f64::from(sh)).ceil() - f64::from(cy) + 1.)
            .max(0.) as u32;
        for y in y0.min(mask.height())..y1.min(mask.height()) {
            for x in x0.min(mask.width())..x1.min(mask.width()) {
                mask.put_pixel(x, y, image::Luma([255]));
            }
        }
    }
    Ok(())
}

fn eroded(mask: &[bool], width: usize, height: usize, x: usize, y: usize, radius: usize) -> bool {
    x >= radius
        && y >= radius
        && x + radius < width
        && y + radius < height
        && (y - radius..=y + radius)
            .all(|yy| (x - radius..=x + radius).all(|xx| mask[yy * width + xx]))
}

fn light_surface(source: &RgbImage, bounds: [u32; 4]) -> [u8; 3] {
    let [x, y, width, height] = bounds;
    let mut hist = [[0usize; 256]; 3];
    let mut count = 0;
    for yy in y.saturating_sub(20)..(y + height + 20).min(source.height()) {
        for xx in x.saturating_sub(20)..(x + width + 20).min(source.width()) {
            let p = source.get_pixel(xx, yy).0;
            let low = *p.iter().min().unwrap();
            let high = *p.iter().max().unwrap();
            if low >= 190 && high - low <= 18 {
                for channel in 0..3 {
                    hist[channel][usize::from(p[channel])] += 1;
                }
                count += 1;
            }
        }
    }
    if count < 8 {
        return [192; 3];
    }
    hist.map(|channel| {
        let mut total = 0;
        let mut middle = [None, None];
        for (value, frequency) in channel.into_iter().enumerate() {
            total += frequency;
            if middle[0].is_none() && total > (count - 1) / 2 {
                middle[0] = Some(value);
            }
            if total > count / 2 {
                middle[1] = Some(value);
                break;
            }
        }
        ((middle[0].unwrap() + middle[1].unwrap()) / 2) as u8
    })
}

/// Structural rules are narrow, unchanged strokes against a light canvas.
/// Each scanline must be a single run. Accept a small square corner cut
/// or a single rectangular tick, never an interior gap, notch or branch.
fn intact_rule(source: &RgbImage, current: &RgbImage, bounds: [u32; 4], area: usize) -> bool {
    let [x, y, w, h] = bounds;
    let (len, thickness) = (w.max(h), w.min(h));
    if thickness > 18 || len < 14 * thickness {
        return false;
    }
    let light = |p: &Rgb<u8>| p.0.iter().all(|&v| v >= 180);
    let clear = (0..len)
        .filter(|&i| {
            let (a, b) = if w > h {
                ((x + i, y - 1), (x + i, y + h))
            } else {
                ((x - 1, y + i), (x + w, y + i))
            };
            light(source.get_pixel(a.0, a.1)) && light(source.get_pixel(b.0, b.1))
        })
        .count();
    if clear * 10 < len as usize * 9 {
        return false;
    }
    let mut ink = None;
    let mut runs = Vec::with_capacity(thickness as usize);
    let mut count = 0;
    for v in 0..thickness {
        let (mut start, mut end) = (len, 0);
        for u in 0..len {
            let (xx, yy) = if w > h {
                (x + u, y + v)
            } else {
                (x + v, y + u)
            };
            let p = source.get_pixel(xx, yy);
            if current.get_pixel(xx, yy) != p {
                return false;
            }
            if light(p) {
                continue;
            }
            if !neutral(&p.0) || p.0.iter().any(|&a| a > 110) || ink.get_or_insert(p) != &p {
                return false;
            }
            if end != 0 && end != u {
                return false;
            }
            start = start.min(u);
            end = u + 1;
            count += 1;
        }
        if end == 0 {
            return false;
        }
        runs.push((start, end));
    }
    if count != area {
        return false;
    }
    let full = (0, len);
    if runs[0] == full {
        runs.reverse();
    }
    let partial = runs.iter().take_while(|&&r| r != full).count();
    if partial == 0 {
        return thickness <= 8 && runs.iter().all(|&r| r == full);
    }
    let (a, b) = runs[0];
    if !runs[..partial].iter().all(|&r| r == (a, b)) || !runs[partial..].iter().all(|&r| r == full)
    {
        return false;
    }
    let corner = thickness <= 8
        && (2..=4).contains(&partial)
        && (a == 0 || b == len)
        && len - (b - a) == partial as u32;
    let tick = (6..=8).contains(&(runs.len() - partial))
        && (2..=10).contains(&partial)
        && (2..=4).contains(&(b - a))
        && a > 0
        && b < len;
    corner || tick
}

/// A prior status pass may have already neutralized a level bar. Require
/// both continuous dark rails, unchanged, and no remaining fill or marks.
fn neutralized_bar(source: &RgbImage, current: &RgbImage, bounds: [u32; 4], area: usize) -> bool {
    let [x, y, w, h] = bounds;
    if w > 24 || h < 8 * w || area != w as usize * h as usize {
        return false;
    }
    let fill = current.get_pixel(x, y);
    if fill.0[0] < 190 || fill.0 != [fill.0[0]; 3] {
        return false;
    }
    (y..y + h).all(|yy| {
        [x - 1, x + w].into_iter().all(|xx| {
            let rail = source.get_pixel(xx, yy);
            rail.0.iter().all(|&v| v < 75) && current.get_pixel(xx, yy) == rail
        }) && (x..x + w)
            .all(|xx| source.get_pixel(xx, yy).0 == [128; 3] && current.get_pixel(xx, yy) == fill)
    })
}

/// Eight-connected source components with a one-bit visited map. No full-frame
/// f32 probability map or u32 label image is retained by the application. Only
/// one candidate exists at a time; the visitor owns the bounded edit plan.
pub(super) fn visit_page(
    source: &RgbImage,
    current: &RgbImage,
    protected: &GrayImage,
    legend: bool,
    mut visit: impl FnMut(&Candidate) -> Result<()>,
) -> Result<Oversized> {
    let (width, height) = source.dimensions();
    let pixels = u64::from(width) * u64::from(height);
    ensure!(
        pixels <= crate::ingest::MAX_PIXELS,
        "Imagem excede o limite de preenchimentos"
    );
    if pixels == 0 {
        return Ok(Oversized::default());
    }
    let count = pixels as usize;
    let mut visited = vec![0u64; count.div_ceil(64)];
    let mut queue = VecDeque::new();
    let mut points = Vec::new();
    let raw = source.as_raw();
    let mut oversized = Oversized::default();
    for seed in 0..count {
        if visited[seed / 64] & (1 << (seed % 64)) != 0 || !neutral(&raw[seed * 3..seed * 3 + 3]) {
            continue;
        }
        visited[seed / 64] |= 1 << (seed % 64);
        queue.push_back(seed as u32);
        points.clear();
        let (mut left, mut top, mut right, mut bottom, mut area) = (width, height, 0, 0, 0usize);
        let mut bounded = true;
        let mut vetoed = false;
        while let Some(index) = queue.pop_front() {
            let (x, y) = (index % width, index / width);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x);
            bottom = bottom.max(y);
            area += 1;
            vetoed |= protected.as_raw()[index as usize] > 0;
            bounded &= right - left < MAX_COMPONENT_WIDTH as u32
                && bottom - top < MAX_COMPONENT_HEIGHT as u32;
            if bounded {
                points.push(index);
            } else {
                points.clear();
            }
            for yy in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    let next = (yy * width + xx) as usize;
                    if visited[next / 64] & (1 << (next % 64)) == 0
                        && neutral(&raw[next * 3..next * 3 + 3])
                    {
                        visited[next / 64] |= 1 << (next % 64);
                        queue.push_back(next as u32);
                    }
                }
            }
        }
        let (w, h) = ((right - left + 1) as usize, (bottom - top + 1) as usize);
        if vetoed || area < 40 || w < 6 || h < 6 || area * 10 < w * h * 4 {
            continue;
        }
        // A border-connected backing plane is not an enclosed equipment fill.
        // A plausible enclosed fill outside the trained window cannot be certified.
        if !bounded {
            if left != 0 && top != 0 && right + 1 != width && bottom + 1 != height {
                let bounds = [left, top, w as u32, h as u32];
                if oversized.intact_rules.len() < MAX_PLAN_REGIONS
                    && (intact_rule(source, current, bounds, area)
                        || structure::arrow(source, current, bounds)
                        || structure::retained_rule(source, current, bounds)
                        || drawings::grid(source, current, bounds))
                {
                    oversized.intact_rules.push(bounds);
                    continue;
                }
                if oversized.neutralized_bars.len() < MAX_PLAN_REGIONS
                    && neutralized_bar(source, current, bounds, area)
                {
                    oversized.neutralized_bars.push(bounds);
                    continue;
                }
                if oversized.static_symbols.len() < MAX_PLAN_REGIONS
                    && (structure::composite(source, current, bounds)
                        || drawings::sequence_exit(source, current, bounds)
                        || (legend && drawings::sample(source, current, bounds)))
                {
                    oversized.static_symbols.push(bounds);
                    continue;
                }
                oversized.total += 1;
                if oversized.areas.len() < MAX_PLAN_REGIONS {
                    oversized
                        .areas
                        .push(([left, top, w as u32, h as u32], area));
                }
            }
            continue;
        }
        // The edit plan is transactional. After a blocking component, bound
        // the remaining work to collecting other oversized locations.
        if oversized.total != 0 {
            continue;
        }
        let mut mask = vec![false; w * h];
        for &index in &points {
            mask[((index / width - top) as usize) * w + (index % width - left) as usize] = true;
        }
        let mut core = Vec::new();
        let mut editable = Vec::new();
        for y in 0..h {
            for x in 0..w {
                if eroded(&mask, w, h, x, y, 2) {
                    core.push(((y + PATCH / 2 - h / 2) * PATCH + x + PATCH / 2 - w / 2) as u16);
                }
                if eroded(&mask, w, h, x, y, 1)
                    && neutral(&current.get_pixel(left + x as u32, top + y as u32).0)
                {
                    editable.push((y * w + x) as u16);
                }
            }
        }
        if core.len() < 4 || core.len() * 100 < area * 4 || editable.is_empty() {
            continue;
        }
        let bounds = [left, top, w as u32, h as u32];
        visit(&Candidate {
            bounds,
            core,
            editable,
            fill: light_surface(source, bounds),
        })?;
    }
    if oversized.total != 0 {
        return Err(oversized.into());
    }
    Ok(oversized)
}

#[cfg(test)]
pub(super) fn visit_candidates(
    source: &RgbImage,
    current: &RgbImage,
    protected: &GrayImage,
    visit: impl FnMut(&Candidate) -> Result<()>,
) -> Result<Oversized> {
    visit_page(source, current, protected, false, visit)
}

#[cfg(test)]
pub(super) fn candidates(
    source: &RgbImage,
    current: &RgbImage,
    protected: &GrayImage,
) -> Result<Vec<Candidate>> {
    let mut result = Vec::new();
    visit_candidates(source, current, protected, |candidate| {
        result.push(candidate.clone());
        Ok(())
    })?;
    Ok(result)
}

pub(super) fn patch(source: &RgbImage, bounds: [u32; 4]) -> Vec<f32> {
    let [x, y, w, h] = bounds;
    let left = i64::from(x + w / 2) - PATCH as i64 / 2;
    let top = i64::from(y + h / 2) - PATCH as i64 / 2;
    let mut input = vec![192.0_f32 / 255.; 3 * PATCH * PATCH];
    for y in 0..PATCH {
        for x in 0..PATCH {
            let (sx, sy) = (left + x as i64, top + y as i64);
            if sx >= 0
                && sy >= 0
                && sx < i64::from(source.width())
                && sy < i64::from(source.height())
            {
                let pixel = source.get_pixel(sx as u32, sy as u32).0;
                for channel in 0..3 {
                    input[channel * PATCH * PATCH + y * PATCH + x] =
                        f32::from(pixel[channel]) / 255.;
                }
            }
        }
    }
    input
}

//! Color evidence in the source plane, checked before the cleanup audit.
use super::*;
use crate::cv::components::FloodFill;
use image::GrayImage;

type BoxPx = [u32; 4]; // left, top, exclusive right and bottom
struct Surface<'a> {
    src: &'a RgbImage,
    out: &'a mut RgbImage,
    guard: &'a GrayImage,
    keep: Vec<BoxPx>,
    annunciators: Vec<BoxPx>,
}

impl Surface<'_> {
    fn set(&mut self, x: u32, y: u32, value: u8) {
        if self.guard.get_pixel(x, y)[0] == 0
            && self.src.get_pixel(x, y) == self.out.get_pixel(x, y)
            && !self
                .keep
                .iter()
                .any(|&[l, t, r, b]| (l..r).contains(&x) && (t..b).contains(&y))
        {
            self.out.put_pixel(x, y, Rgb([value; 3]));
        }
    }

    // A magenta question mark lies over an instrument. The level bar
    // restoration can split its hook. Identify the intact source glyph
    // (shoulders, right bend, narrow stem and detached aligned dot).
    // Only restore paper or a rail from matching neutral neighbours.
    // Never repaint the reconstructed bar or a crossing.
    fn question(&mut self, [l, t, r, b]: BoxPx) {
        let (w, h) = (r - l, b - t);
        if !(18..=88).contains(&w)
            || h * 4 < w * 3
            || h * 5 > w * 6
            || b + h / 2 >= self.src.height()
        {
            return;
        }
        let ink = |x, y| violet(self.src.get_pixel(x, y).0);
        let count = |a, c, y| (a..c).filter(|&x| ink(x, y)).count() as u32;
        let mid = l + w / 2;
        if !(t + h / 4..t + h / 2).any(|y| ink(l + w / 6, y) && ink(r - w / 6, y) && !ink(mid, y))
            || !(t + h / 2..t + 2 * h / 3).any(|y| !ink(l + w / 6, y) && ink(r - w / 4, y))
            || count(l, r, b - 1) * 2 > w
            || !ink(mid, b - 1)
        {
            return;
        }
        let Some(dot) = (b..b + h / 4).find(|&y| ink(mid, y)) else {
            return;
        };
        let Some(end) = (dot..=b + h / 2).find(|&y| !ink(mid, y)) else {
            return;
        };
        if dot == b
            || (end - dot) * 6 < h
            || (end - dot) * 2 > h
            || !(b..dot).all(|y| count(l, r, y) == 0)
            || !(dot..end).all(|y| {
                (w / 6..=w / 2).contains(&count(l, r, y))
                    && !ink(l + w / 6, y)
                    && !ink(r - w / 6, y)
            })
        {
            return;
        }
        let pad = w / 8;
        for y in t..end {
            for x in l.saturating_sub(pad)..(r + pad).min(self.src.width()) {
                let [a, g, c] = self.src.get_pixel(x, y).0;
                // ClearType can separate the red and blue edges, including
                // a half-step over black. Require adjacent magenta ink.
                if violet([a, g, c])
                    || (a.max(c) > g
                        && ((x.saturating_sub(pad)).max(l)..(x + pad + 1).min(r))
                            .any(|u| violet(self.src.get_pixel(u, y).0)))
                {
                    let value = self.support(x, y, w).unwrap_or_else(|| luma([a, g, c]));
                    self.set(x, y, value);
                }
            }
        }
    }

    fn support(&self, x: u32, y: u32, width: u32) -> Option<u8> {
        let sample = |dx: i32, dy: i32| {
            for k in 1..=width as i32 {
                let i = x.checked_add_signed(dx * k)?;
                let j = y.checked_add_signed(dy * k)?;
                let p = self.src.get_pixel_checked(i, j)?.0;
                if px_sat(p) == 0 {
                    return Some(p[0]);
                }
            }
            None
        };
        let pair = |dx: i32, dy: i32| {
            let a = sample(dx, dy)?;
            (a == sample(-dx, -dy)?).then_some(a)
        };
        // A matching rail has priority over the surrounding canvas.
        [pair(0, 1), pair(1, 0)]
            .into_iter()
            .flatten()
            .min()
            .or_else(|| pair(1, 1))
            .or_else(|| pair(1, -1))
    }
}

fn violet([r, g, b]: [u8; 3]) -> bool {
    r.min(b) > 140 && r.min(b).saturating_sub(g) > 50
}

mod frames;
mod ink;
#[cfg(test)]
mod tests;

pub(super) fn apply(
    source: &RgbImage,
    image: &mut RgbImage,
    guard: &GrayImage,
    page: &Page,
    settings: &Settings,
) {
    if !settings.remove_colored_borders
        || !settings.remove_dynamic_status
        || source.dimensions() != image.dimensions()
        || source.dimensions() != guard.dimensions()
    {
        return;
    }
    let (w, h) = source.dimensions();
    let keep = page
        .regions
        .iter()
        .filter(|r| {
            r.manual && !r.remove
                || r.kind == Kind::Protect
                || r.review_choice == Some(crate::model::ReviewChoice::Keep)
        })
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .map(|r| {
            let (a, b, c, d) = r.to_pixel_rect(w, h);
            [a, b, c, d]
        })
        .collect();
    let mut surface = Surface {
        src: source,
        out: image,
        guard,
        keep,
        annunciators: page
            .regions
            .iter()
            .filter(|r| {
                r.kind == Kind::Tag
                    && !r.manual
                    && r.confidence.is_some_and(|c| c >= 0.95)
                    && r.text.starts_with("XY-")
            })
            .filter_map(|r| r.rect.clipped_local(page.crop))
            .map(|r| {
                let (a, b, c, d) = r.to_pixel_rect(w, h);
                [a, b, c, d]
            })
            .collect(),
    };
    let size = (w as usize, h as usize);
    let mut seen = vec![false; size.0 * size.1];
    let mut flood = FloodFill::default();
    for (x, y, p) in source.enumerate_pixels() {
        let rgb = p.0;
        if px_sat(rgb) < 30 || surface.out.get_pixel(x, y) != p || guard.get_pixel(x, y)[0] != 0 {
            continue;
        }
        let index = y as usize * size.0 + x as usize;
        if seen[index] {
            continue;
        }
        if rgb == [255, 0, 0] && surface.dashes(x, y) {
            continue;
        }
        // Station perimeter detection needs the original toolbar and rails.
        if rgb == [0, 255, 255] {
            continue;
        }
        if matches!(rgb, [255, 198, 39] | [238, 49, 36]) && surface.corner(x, y) {
            continue;
        }
        if !matches!(
            rgb,
            [255, 0, 255] | [255, 0, 0] | [238, 49, 36] | [0, 191, 191]
        ) {
            surface.fringe(x, y, rgb);
            continue;
        }
        let (a, b, c, d) = flood.bounds(
            size,
            (x as usize, y as usize),
            &mut seen,
            1,
            |i, j, _, _| {
                let q = source.get_pixel(i as u32, j as u32).0;
                q == rgb || (rgb == [255, 0, 255] && violet(q))
            },
        );
        let rect = [a as u32, b as u32, c as u32 + 1, d as u32 + 1];
        if rgb == [255, 0, 255] {
            surface.question(rect);
        }
        surface.frame(rect, rgb);
    }
}

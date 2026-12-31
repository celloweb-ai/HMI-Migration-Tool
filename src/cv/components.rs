//! Reusable bounded flood fill with caller-supplied pixel classification.
use std::collections::VecDeque;
#[derive(Default)]
pub(crate) struct FloodFill {
    queue: VecDeque<(usize, usize)>,
}
pub(crate) struct Component {
    pub points: Vec<(usize, usize)>,
    pub bounds: (usize, usize, usize, usize),
}
impl FloodFill {
    /// Four-connected flat surface, away from the crop border. The caller
    /// decides which seed colors are eligible for each equipment symbol.
    pub(crate) fn enclosed_surface(
        &mut self,
        source: &image::RgbImage,
        (x0, y0): (u32, u32),
        (sw, sh): (usize, usize),
        seed: (usize, usize),
        seen: &mut [bool],
        color: [u8; 3],
    ) -> Option<Component> {
        let cc = self.take((sw, sh), seed, seen, 1, |xx, yy, dx, dy| {
            dx.abs() + dy.abs() == 1
                && source
                    .get_pixel(x0 + xx as u32, y0 + yy as u32)
                    .0
                    .iter()
                    .zip(color)
                    .all(|(a, b)| a.abs_diff(b) <= 4)
        });
        let (a, b, c, d) = cc.bounds;
        if a == 0 || b == 0 || c + 1 == sw || d + 1 == sh || cc.points.len() < 8 {
            return None;
        }
        Some(cc)
    }

    pub fn take(
        &mut self,
        size: (usize, usize),
        seed: (usize, usize),
        visited: &mut [bool],
        radius: i32,
        accepts: impl Fn(usize, usize, i32, i32) -> bool,
    ) -> Component {
        self.measure::<true>(size, seed, visited, radius, accepts)
    }
    // A solid surface may span the entire canvas. Keep the queue and
    // bounds, but never allocate a coordinate pair per surface pixel.
    pub fn bounds(
        &mut self,
        size: (usize, usize),
        seed: (usize, usize),
        visited: &mut [bool],
        radius: i32,
        accepts: impl Fn(usize, usize, i32, i32) -> bool,
    ) -> (usize, usize, usize, usize) {
        self.measure::<false>(size, seed, visited, radius, accepts)
            .bounds
    }
    fn measure<const COLLECT: bool>(
        &mut self,
        size: (usize, usize),
        seed: (usize, usize),
        visited: &mut [bool],
        radius: i32,
        accepts: impl Fn(usize, usize, i32, i32) -> bool,
    ) -> Component {
        let (width, height) = size;
        let (mut minx, mut miny, mut maxx, mut maxy) = (seed.0, seed.1, seed.0, seed.1);
        let mut points = Vec::new();
        self.queue.clear();
        visited[seed.1 * width + seed.0] = true;
        self.queue.push_back(seed);
        while let Some((x, y)) = self.queue.pop_front() {
            if COLLECT {
                points.push((x, y));
            }
            minx = minx.min(x);
            miny = miny.min(y);
            maxx = maxx.max(x);
            maxy = maxy.max(y);
            for dy in -radius..=radius {
                for dx in -radius..=radius {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= width as i32 || ny >= height as i32 {
                        continue;
                    }
                    let (nx, ny) = (nx as usize, ny as usize);
                    let index = ny * width + nx;
                    if !visited[index] && accepts(nx, ny, dx, dy) {
                        visited[index] = true;
                        self.queue.push_back((nx, ny));
                    }
                }
            }
        }
        Component {
            points,
            bounds: (minx, miny, maxx, maxy),
        }
    }
}

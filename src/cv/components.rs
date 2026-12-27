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

//! Bounded uniform-grid queries for occurrence links and overlap review.
use crate::model::BoxN;
const GRID: u32 = 32;
const MAX_CANDIDATES: usize = 4096;
#[derive(Default)]
pub(super) struct Spatial {
    entries: Vec<(usize, BoxN)>,
    cells: Vec<Vec<usize>>,
    large: Vec<usize>,
}
impl Spatial {
    pub fn new(regions: impl IntoIterator<Item = (usize, BoxN)>) -> Self {
        let mut out = Self {
            cells: vec![Vec::new(); (GRID * GRID) as usize],
            ..Self::default()
        };
        for (id, rect) in regions {
            let index = out.entries.len();
            out.entries.push((id, rect));
            let (a, b, c, d) = rect.to_pixel_rect(GRID, GRID);
            if (c - a) * (d - b) > 16 {
                out.large.push(index);
                continue;
            }
            for y in b..d {
                for x in a..c {
                    out.cells[(y * GRID + x) as usize].push(index);
                }
            }
        }
        out
    }
    pub fn query(&self, rect: BoxN) -> Option<Vec<usize>> {
        let (a, b, c, d) = rect.to_pixel_rect(GRID, GRID);
        let mut seen = std::collections::HashSet::new();
        let mut result = Vec::new();
        let overlaps = |r: BoxN| {
            r.x < rect.x + rect.w
                && rect.x < r.x + r.w
                && r.y < rect.y + rect.h
                && rect.y < r.y + r.h
        };
        for &index in self.large.iter().chain(
            (b..d)
                .flat_map(|y| (a..c).flat_map(move |x| self.cells[(y * GRID + x) as usize].iter())),
        ) {
            if seen.insert(index) && overlaps(self.entries[index].1) {
                result.push(self.entries[index].0);
                if result.len() > MAX_CANDIDATES {
                    return None;
                }
            }
        }
        result.sort_unstable();
        Some(result)
    }
}
pub(super) fn expanded(rect: BoxN, dx: f32, dy: f32) -> BoxN {
    let x = (rect.x - dx).max(0.);
    let y = (rect.y - dy).max(0.);
    BoxN {
        x,
        y,
        w: (rect.x + rect.w + dx).min(1.) - x,
        h: (rect.y + rect.h + dy).min(1.) - y,
    }
}

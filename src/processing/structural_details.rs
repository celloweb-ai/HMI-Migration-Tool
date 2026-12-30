//! Restore small fixed features that can share a palette with dynamic overlays.
//! Native HMI rasters retain solid runs and exact palette entries. Require shape
//! evidence in addition to the color, and never infer a glyph from an OCR label.
use super::*;
use image::GrayImage;

type Color = [u8; 3];
pub(super) type Bounds = (u32, u32, u32, u32);
const STEP: Color = [75, 100, 60];
const PIPE: Color = [95; 3];
const EDGE: Color = [150; 3];
const DARK: Color = [128; 3];
const RED: Color = [255, 0, 0];
const CYAN: Color = [0, 191, 191];
const INK: Color = [0; 3];

/// Compare the two original frames with the finished native plane, after
/// protection, straight-line recovery and any other later rendering pass.
#[derive(Default)]
pub(super) struct Frames(Vec<Bounds>, Vec<(Bounds, u8)>);

impl Frames {
    // The gray backing of an inverse letter can touch a process line.
    // Verify every source sample of the transformed letter and ground.
    // A line, a gap or an overwritten glyph invalidates the entire proof.
    pub(super) fn verified_badges(&self, src: &RgbImage, out: &RgbImage) -> Vec<(Bounds, u8)> {
        self.1
            .iter()
            .copied()
            .filter(|&((l, t, r, b), base)| {
                let mut ink = false;
                for y in t..b {
                    for x in l..r {
                        let p = src.get_pixel(x, y).0;
                        if p != [p[0]; 3] || !(128..=221).contains(&p[0]) {
                            return false;
                        }
                        let coverage = u16::from(p[0] - 128) * 255 / 93;
                        let expected = (u16::from(base) * (255 - coverage) / 255) as u8;
                        if out.get_pixel(x, y).0 != [expected; 3] {
                            return false;
                        }
                        ink |= expected < 100;
                    }
                }
                ink
            })
            .collect()
    }

    pub(super) fn inspect(&self, src: &RgbImage, out: &RgbImage, crop: BoxN) -> FrameAudit {
        let mut audit = FrameAudit::default();
        for &(l, t, r, b) in &self.0 {
            let mut lost = 0;
            for y in t..b {
                for x in l..r {
                    if src.get_pixel(x, y).0 == STEP {
                        audit.checked += 1;
                        if luma(out.get_pixel(x, y).0) > 145 {
                            lost += 1;
                        }
                    }
                }
            }
            if lost > 0 {
                let area = BoxN {
                    x: l as f32 / src.width() as f32,
                    y: t as f32 / src.height() as f32,
                    w: (r - l) as f32 / src.width() as f32,
                    h: (b - t) as f32 / src.height() as f32,
                }
                .global(crop);
                audit.findings.push((area, lost));
            }
        }
        audit
    }
}

#[derive(Default)]
pub(super) struct FrameAudit {
    pub checked: usize,
    pub findings: Vec<(BoxN, usize)>,
}

struct Repair<'a> {
    src: &'a RgbImage,
    out: &'a mut RgbImage,
    guard: &'a GrayImage,
    xs: &'a [u32],
    ys: &'a [u32],
    explicit: Vec<Bounds>,
    frames: Frames,
}

impl Repair<'_> {
    fn pixel(&self, x: u32, y: u32) -> Color {
        self.src.get_pixel(x, y).0
    }

    fn locked(&self, (x, y, w, h): Bounds) -> bool {
        // Compare review boxes in rendered coordinates. Cropping and
        // repeated samples can make adjacent source cells different widths.
        let left = self.xs[x as usize];
        let right = self.xs[(x + w) as usize];
        let top = self.ys[y as usize];
        let bottom = self.ys[(y + h) as usize];
        self.explicit
            .iter()
            .any(|&(l, t, r, b)| l < right && r > left && t < bottom && b > top)
    }

    fn paint(&mut self, x: u32, y: u32, c: Color, plate: bool) {
        for j in self.ys[y as usize]..self.ys[y as usize + 1] {
            for i in self.xs[x as usize]..self.xs[x as usize + 1] {
                if plate || self.guard.get_pixel(i, j).0[0] == 0 {
                    self.out.put_pixel(i, j, Rgb(c));
                }
            }
        }
    }
    fn put(&mut self, x: u32, y: u32, c: Color) {
        self.paint(x, y, c, false);
    }

    fn border(&self, (x, y, w, h): Bounds, c: Color) -> bool {
        x + w <= self.src.width()
            && y + h <= self.src.height()
            && (y..y + h).all(|j| self.pixel(x, j) == c && self.pixel(x + w - 1, j) == c)
            && (x..x + w).all(|i| self.pixel(i, y) == c && self.pixel(i, y + h - 1) == c)
    }

    // A sequence node has a second, smaller frame enclosing its step number.
    // The connecting arrow can interrupt the long edges of the outer frame.
    fn step(&mut self, x: u32, y: u32, w: u32) {
        if x < 100 || y < 12 || x + w + 12 > self.src.width() || y + 28 >= self.src.height() {
            return;
        }
        let Some(h) = (13..=19).find(|&h| self.border((x, y, w, h), STEP)) else {
            return;
        };
        let Some(right) = (x + w + 2..=x + w + 11)
            .rev()
            .find(|&i| self.pixel(i, y) == STEP && self.pixel(i, y + h) == STEP)
        else {
            return;
        };
        let mut top = y;
        let mut bottom = y + h;
        while top > y - 12 && self.pixel(right, top - 1) == STEP {
            top -= 1;
        }
        while bottom < y + h + 9 && self.pixel(right, bottom + 1) == STEP {
            bottom += 1;
        }
        if top + 3 >= y
            || bottom < y + h + 2
            || self.pixel(x, top) != STEP
            || self.pixel(x, bottom) != STEP
        {
            return;
        }
        let mut left = right;
        let mut gaps = 0;
        while left > 0 && right - left < 620 {
            let i = left - 1;
            if self.pixel(i, top) != STEP || self.pixel(i, bottom) != STEP {
                if gaps >= 3
                    || i == 0
                    || self.pixel(i - 1, top) != STEP
                    || self.pixel(i - 1, bottom) != STEP
                {
                    break;
                }
                gaps += 1;
            }
            left = i;
        }
        if right - left < 120 || self.pixel(left, y) != STEP || self.pixel(left, y + h) != STEP {
            return;
        }
        self.frames.0.push((
            self.xs[left as usize],
            self.ys[top as usize],
            self.xs[right as usize + 1],
            self.ys[bottom as usize + 1],
        ));
        // A protected suffix inside the caption does not include the node's
        // two frames. Keep only the requested pixels untouched in that case.
        let reviewed = self.locked((left, top, right - left + 1, bottom - top + 1));
        let active = self.pixel(x + 1, y + 1) == DARK && self.pixel(left + 4, top + 4) == DARK;
        for j in top..=bottom {
            for i in left..=right {
                if reviewed && self.locked((i, j, 1, 1)) {
                    continue;
                }
                let p = self.pixel(i, j);
                if p == STEP {
                    self.put(i, j, PIPE);
                } else if i > x && i < x + w - 1 && j > y && j < y + h - 1
                    || active && p[0] == p[1] && p[1] == p[2] && p[0] <= 192
                {
                    let v = if active {
                        (u16::from(p[0]) * 3 / 2).min(192) as u8
                    } else {
                        luma(p)
                    };
                    self.put(i, j, [v; 3]);
                }
            }
        }
    }

    // A faint engraved plate has a full rim, a level gray ground and several
    // separate character strokes spanning most of the width. Exclude readouts
    // (lighter background), solid lamps, and unframed digits.
    fn relief(&mut self, x: u32, y: u32, w: u32) {
        let Some(h) = (13..=18).find(|&h| self.border((x, y, w, h), EDGE)) else {
            return;
        };
        if self.locked((x, y, w, h)) {
            return;
        }
        let mut columns = 0;
        let mut ink = 0;
        let mut space = 0;
        for i in x + 1..x + w - 1 {
            let start = ink;
            for j in y + 1..y + h - 1 {
                let p = self.pixel(i, j);
                if p != [p[0]; 3] || !(150..=192).contains(&p[0]) {
                    return;
                }
                ink += u32::from(p[0] < 182);
            }
            if ink > start {
                columns += 1;
            } else if columns > 0 && i < x + w - 4 {
                space += 1;
            }
        }
        if columns * 2 < w || ink < w * 2 || space == 0 {
            return;
        }
        self.draw_plate((x, y, w, h), EDGE, 192);
    }

    // Inverse letters on a small motor badge, or a rotated three-letter
    // interlock inside a black rectangle. A blank square has no ink at all.
    fn inverse(&mut self, x: u32, y: u32, w: u32, c: Color) {
        let rotated = c == INK;
        let (lo, hi) = if rotated { (21, 32) } else { (13, 17) };
        if y + hi > self.src.height() || x == 0 || x + w >= self.src.width() {
            return;
        }
        let wide = w >= 22;
        let Some(h) = (lo..=hi).rev().find(|&h| {
            if wide {
                h == 14
                    && (x..x + w).all(|i| self.pixel(i, y + h - 1) == c)
                    && (y..y + h).all(|j| self.pixel(x, j) == c)
            } else {
                self.border((x, y, w, h), c)
            }
        }) else {
            return;
        };
        if self.locked((x, y, w, h)) {
            return;
        }
        let bg = if rotated {
            self.pixel(x + 1, y + h - 2)
        } else {
            c
        };
        if bg != RED && bg != DARK {
            return;
        }
        let mut ink = 0;
        let mut rows = 0;
        let mut neighbors = [0; 2];
        for j in y + 1..y + h - 1 {
            let before = ink;
            for i in x + 1..x + w - u32::from(!wide) {
                let p = self.pixel(i, j);
                if p == bg {
                    continue;
                }
                if bg == RED && (p[0] != 255 || p[1] != p[2])
                    || bg == DARK && (p[0] < 128 || p != [p[0]; 3])
                {
                    return;
                }
                ink += u32::from(if bg == RED { p[1] > 48 } else { p[0] > 148 });
            }
            if ink > before {
                rows += 1;
            }
            for i in [x - 1, x + w] {
                match self.pixel(i, j) {
                    [192, 192, 192] => neighbors[0] += 1,
                    [210, 210, 210] => neighbors[1] += 1,
                    _ => {}
                }
            }
        }
        if rows < h / 2
            || ink < w
            || ink * 2 > w * h
            || (!rotated && neighbors[0] + neighbors[1] < h / 2)
        {
            return;
        }
        let base = if neighbors[1] > neighbors[0] {
            210
        } else {
            192
        };
        if !rotated && !wide && bg == DARK {
            self.frames.1.push((
                (
                    self.xs[x as usize],
                    self.ys[y as usize],
                    self.xs[(x + w) as usize],
                    self.ys[(y + h) as usize],
                ),
                base,
            ));
        }
        self.draw_plate((x, y, w, h), bg, base);
    }

    fn draw_plate(&mut self, (x, y, w, h): Bounds, bg: Color, base: u8) {
        // Only explicit review decisions veto these whole-plate operations:
        // automatic safety masks also include the letters whose polarity is wrong.
        for j in y..y + h {
            for i in x..x + w {
                let p = self.pixel(i, j);
                let coverage = match bg {
                    EDGE => u16::from(192 - p[0]) * 255 / 42,
                    RED => u16::from(p[1]),
                    _ => u16::from(p[0].saturating_sub(128)) * 255 / 93,
                }
                .min(255);
                let v = if p == INK {
                    0
                } else {
                    (u16::from(base) * (255 - coverage) / 255) as u8
                };
                self.paint(i, j, [v; 3], true);
            }
        }
    }

    // Square lamps keep a single rim even if their active fill and the cyan
    // annunciation bezel have both been desaturated earlier in the pipeline.
    fn lamp(&mut self, x: u32, y: u32, w: u32) {
        if !self.border((x, y, w, w), EDGE)
            || self.locked((x, y, w, w))
            || !(y + 1..y + w - 1).all(|j| (x + 1..x + w - 1).all(|i| self.pixel(i, j) == DARK))
        {
            return;
        }
        for j in y..y + w {
            for i in x..x + w {
                let v = if i == x || i == x + w - 1 || j == y || j == y + w - 1 {
                    140
                } else {
                    192
                };
                self.paint(i, j, [v; 3], true);
            }
        }
        if x < 5
            || y < 5
            || x + w + 5 > self.src.width()
            || y + w + 5 > self.src.height()
            || self.locked((x - 5, y - 5, w + 10, w + 10))
        {
            return;
        }
        if !(2..=5).any(|d| self.pixel(x - d, y + w / 2) == CYAN)
            || !(1..=4).any(|d| self.pixel(x + w + d, y + w / 2) == CYAN)
        {
            return;
        }
        for j in y - 5..y + w + 5 {
            for i in x - 5..x + w + 5 {
                if self.pixel(i, j) == CYAN {
                    self.put(i, j, [192; 3]);
                }
            }
        }
    }

    // Paired caps at a vertical pipe end. The narrow gap is deliberate.
    fn cap(&mut self, x: u32, y: u32, w: u32) {
        if y + 10 > self.src.height()
            || !(y + 6..y + 10).all(|j| self.pixel(x + w / 2, j) == PIPE)
            || !(x..x + w).all(|i| {
                [1, 4, 5].iter().all(|&d| self.pixel(i, y + d) == PIPE)
                    && self.pixel(i, y + 2) == [192; 3]
            })
            || self.locked((x, y, w, 6))
        {
            return;
        }
        for j in [y, y + 1, y + 4, y + 5] {
            for i in x..x + w {
                self.put(i, j, PIPE);
            }
        }
    }

    // Colored exclamation icons have a dark flat edge and a tapered tip.
    // Work in the icon's orientation, from its long edge toward its apex.
    fn triangle(&mut self, x: u32, y: u32, w: u32) {
        if x < 5 || y < 19 || x + w + 6 > self.src.width() || y + 19 > self.src.height() {
            return;
        }
        let cx = x + w / 2;
        let amber = [229, 178, 35];
        let down = self.pixel(cx, y + 1) == [0, 171, 171];
        if !down && self.pixel(cx, y - 1) != amber {
            return;
        }
        let row = |d| if down { y + d } else { y - d };
        let tint = if down { [0, 171, 171] } else { amber };
        let Some(height) = (12..=16).find(|&d| {
            self.pixel(cx, row(d)) == INK
                && self.pixel(cx, row(d - 1)) == INK
                && self.pixel(cx, row(d - 2)) == tint
                && self.pixel(cx - 1, row(d)) != INK
                && self.pixel(cx + 1, row(d)) != INK
        }) else {
            return;
        };
        let top = y.min(row(height));
        if self.locked((x - 2, top, w + 4, height + 1))
            || self.pixel(cx, row(3)) != INK
            || self.pixel(cx, row(6)) != INK
        {
            return;
        }
        let bg = self.pixel(cx - 4, row(height));
        if !matches!(bg, [192, 192, 192] | [210, 210, 210]) {
            return;
        }
        // A coarse automatic unit box sometimes covers the alarm under a
        // motor badge. Require amber fill on both sides of the exclamation
        // and a solid base before overriding that mask. The explicit review
        // veto above still applies. Only a gap between two actual housing
        // endpoints may receive new ink.
        let amber_alarm = !down
            && (cx - 3..=cx + 3).all(|i| self.pixel(i, row(1)) == amber)
            && [3, 6].iter().all(|&d| {
                self.pixel(cx - 2, row(d)) == amber && self.pixel(cx + 2, row(d)) == amber
            });
        for d in 0..=height {
            let j = row(d);
            // Find the actual black perimeter on either side of the fill.
            let mut l = cx;
            let mut r = cx;
            while l > x - 1 && matches!(self.pixel(l-1,j),p if p==INK || p==tint) {
                l -= 1;
            }
            while r < x + w && matches!(self.pixel(r+1,j),p if p==INK || p==tint) {
                r += 1;
            }
            for i in l..=r {
                let p = self.pixel(i, j);
                if p == INK || p == tint {
                    self.paint(i, j, bg, amber_alarm);
                }
            }
        }
        // Restore a continuous line only with direct horizontal evidence.
        if !down && bg == [210; 3] && self.pixel(x + w + 2, y + 1) == [192; 3] {
            // The alarm can obscure a small arc of the motor housing. Join
            // only two nearby, opposing ends on the boundary of the two grays.
            let high = (y - 5..y).rev().find_map(|j| {
                (x + w + 1..=x + w + 4)
                    .find(|&i| self.pixel(i, j) == INK)
                    .map(|i| (i, j))
            });
            let low = (y + 1..=y + 4).find_map(|j| {
                (cx..x + w)
                    .rev()
                    .find(|&i| self.pixel(i, j) == INK)
                    .map(|i| (i, j))
            });
            if let (Some((r, t)), Some((l, b))) = (high, low) {
                if (2..=8).contains(&(r - l)) && !self.locked((l, t, r - l + 1, b - t + 1)) {
                    // Earlier cleanup may shave one rendered corner off the
                    // next diagonal sample. Preserve its original black pixels
                    // only, never bridge a gap already present in the source.
                    if amber_alarm
                        && self.pixel(r + 1, t - 1) == INK
                        && !self.locked((r + 1, t - 1, 1, 1))
                    {
                        self.put(r + 1, t - 1, INK);
                    }
                    let n = (b - t).max(r - l);
                    for s in 0..=n {
                        self.paint(
                            l + ((r - l) * s + n / 2) / n,
                            b - ((b - t) * s + n / 2) / n,
                            INK,
                            amber_alarm,
                        );
                    }
                }
            }
        }
        if down
            && self.pixel(x - 2, y - 1) == PIPE
            && self.pixel(x + w + 1, y - 1) == PIPE
            && (x..x + w).all(|i| self.pixel(i, y - 1) == PIPE)
        {
            for i in x - 4..=x + w + 2 {
                for j in y - 1..=y {
                    if self.pixel(i, j) == PIPE
                        || (j == y && (x..x + w).contains(&i))
                        || (self.pixel(x - 5, y - 1) == PIPE && self.pixel(i, j) == [255, 0, 255])
                    {
                        self.put(i, j, PIPE);
                    }
                }
            }
        }
    }

    // A motor has concentric rings over a tapered plinth. Recolor only the
    // enclosed state fill. The shaft, both contours and the base remain ink.
    fn motor(&mut self, x: u32, y: u32, w: u32) {
        if x == 0
            || x + w >= self.src.width()
            || y < 42
            || self.pixel(x + w / 2, y - 1) != DARK
            || self.locked((x - 1, y - 42, w + 2, 43))
        {
            return;
        }
        // The body may be one source pixel off the base axis. Some heads
        // already have a neutral annulus, leaving just the plinth active.
        let Some((x, mid)) = (x - 1..=x + 1).find_map(|l| {
            (y - 23..=y - 18)
                .find(|&j| {
                    let annulus = self.pixel(l + 3, j);
                    self.pixel(l, j) == INK
                        && self.pixel(l + w - 1, j) == INK
                        && matches!(annulus, DARK | [192, 192, 192])
                        && self.pixel(l + w - 4, j) == annulus
                        && (l + 6..=l + 10).any(|i| self.pixel(i, j) == INK)
                        && (l + w - 11..=l + w - 7).any(|i| self.pixel(i, j) == INK)
                })
                .map(|j| (l, j))
        }) else {
            return;
        };
        let Some(top) = (mid - 18..mid - 12)
            .find(|&j| self.pixel(x + w / 2, j) == INK && self.pixel(x + w / 2 - 1, j) == INK)
        else {
            return;
        };
        for j in top + 1..y {
            let Some(l) = (x..x + w / 2).find(|&i| self.pixel(i, j) == INK) else {
                continue;
            };
            let Some(r) = (x + w / 2..x + w).rev().find(|&i| self.pixel(i, j) == INK) else {
                continue;
            };
            for i in l + 1..r {
                if self.pixel(i, j) == DARK {
                    // A neighboring badge's automatic mask can cross the
                    // plinth. Only its enclosed lower fill may override it.
                    // The entire motor already passed the manual veto.
                    self.paint(i, j, [192; 3], j + w / 3 >= y);
                }
            }
        }
    }

    // A small rounded alarm icon inside a pale field can leave a single
    // black point behind. Match both its black rim and the colored inset.
    fn field_icon(&mut self, x: u32, y: u32, w: u32) {
        if x < 3 || y < 2 || x + w + 2 >= self.src.width() || y + w + 3 >= self.src.height() {
            return;
        }
        let red = [238, 49, 36];
        if self.pixel(x + 1, y + 1) != red
            || self.pixel(x - 2, y) != [221; 3]
            || self.pixel(x + w + 1, y) != [221; 3]
            || self.locked((x - 1, y, w + 2, w + 2))
        {
            return;
        }
        if !(x + 1..x + w - 1).all(|i| {
            self.pixel(i, y + 1) == red
                && self.pixel(i, y + w) == red
                && self.pixel(i, y + w + 1) == INK
        }) || !(y + 2..y + w).all(|j| self.pixel(x, j) == red && self.pixel(x + w - 1, j) == red)
        {
            return;
        }
        for j in y..=y + w + 1 {
            for i in x - 1..=x + w {
                self.put(i, j, [221; 3]);
            }
        }
    }

    // At the bottom of a vertical readout a movable black pointer may
    // straddle the corner. Require both side rails and the pale channel.
    fn gauge(&mut self, x: u32, y: u32, w: u32) {
        if y < 10 || x < 9 || y + 5 >= self.src.height() || self.locked((x - 8, y - 5, w + 8, 10)) {
            return;
        }
        if !(y - 9..y).all(|j| {
            self.pixel(x, j) == INK
                && self.pixel(x + w - 1, j) == INK
                && matches!(self.pixel(x + 1, j), DARK | [221, 221, 221])
        }) || self.pixel(x - 1, y - 1) != INK
            || self.pixel(x - 7, y - 4) != INK
            || self.pixel(x - 7, y - 5) != INK
            || self.pixel(x - 8, y - 1) != INK
            || self.pixel(x - 9, y - 1) != [210; 3]
        {
            return;
        }
        for j in y - 5..=y + 2 {
            for i in x - 8..x {
                if self.pixel(i, j) == INK {
                    self.put(i, j, [210; 3]);
                }
            }
        }
        for i in x..x + w {
            self.put(i, y, INK);
        }
        for j in y - 5..y {
            self.put(x, j, INK);
        }
    }

    // A subpixel text edge has rising RGB values, immediately to the
    // right of a dark stroke. Only desaturate the surviving edge itself.
    // In particular, never put back letters of a cleared value.
    fn text_edge(&mut self, x: u32, y: u32, c: Color) {
        let left = self.pixel(x - 1, y);
        if left[1] > 50 || left[2] > 80 || self.locked((x, y, 1, 1)) {
            return;
        }
        for j in self.ys[y as usize]..self.ys[y as usize + 1] {
            for i in self.xs[x as usize]..self.xs[x as usize + 1] {
                if self.guard.get_pixel(i, j).0[0] == 0 && self.out.get_pixel(i, j).0 == c {
                    self.out.put_pixel(i, j, Rgb([luma(c); 3]));
                }
            }
        }
    }

    // A tiny colored notch on a gray rail, e.g. a cropped question mark
    // flush with the lower edge. Both ends must be the same long stroke.
    fn rail_notch(&mut self, x: u32, y: u32) {
        if x < 6 || x + 12 >= self.src.width() {
            return;
        }
        let rail = self.pixel(x - 1, y);
        if !matches!(rail, PIPE | EDGE) || !(x - 6..x).all(|i| self.pixel(i, y) == rail) {
            return;
        }
        let mut r = x;
        while r < x + 6 && crate::experion_theme::is_residual_magenta(self.pixel(r, y)) {
            r += 1;
        }
        if !(r..r + 6).all(|i| self.pixel(i, y) == rail)
            || (x..r).any(|i| {
                [y - 1, y + 1]
                    .iter()
                    .any(|&j| crate::experion_theme::is_residual_magenta(self.pixel(i, j)))
            })
            || self.locked((x, y, r - x, 1))
        {
            return;
        }
        for i in x..r {
            self.put(i, y, rail);
        }
    }

    fn run(&mut self, x: u32, y: u32, w: u32, c: Color) {
        match (c, w) {
            (STEP, 20..=38) => self.step(x, y, w),
            (EDGE, 28..=44) => self.relief(x, y, w),
            (EDGE, 18..=22) => self.lamp(x, y, w),
            (DARK | RED, 11..=13) | (DARK, 24) => self.inverse(x, y, w, c),
            (INK, 11..=15) => {
                self.triangle(x, y, w);
                self.field_icon(x, y, w);
                if self.pixel(x, y + 1) == INK {
                    self.inverse(x, y, w, c);
                }
            }
            (INK, 8) => self.gauge(x, y, w),
            (INK, 30..=34) => self.motor(x, y, w),
            (PIPE, 12..=18) => self.cap(x, y, w),
            _ => {}
        }
    }
}

pub(super) fn apply(
    src: &RgbImage,
    out: &mut RgbImage,
    guard: &GrayImage,
    page: &Page,
    settings: &Settings,
) -> Frames {
    let (w, h) = src.dimensions();
    if !settings.remove_dynamic_status
        || !settings.remove_colored_borders
        || w < 10
        || h < 10
        || src.dimensions() != out.dimensions()
        || src.dimensions() != guard.dimensions()
    {
        return Frames::default();
    }
    let (xs, ys) = grid(src);
    let (w, h) = (xs.len() as u32 - 1, ys.len() as u32 - 1);
    let native;
    let src = if (w, h) != src.dimensions() {
        native = RgbImage::from_fn(w, h, |x, y| {
            *src.get_pixel(
                (xs[x as usize] + xs[x as usize + 1] - 1) / 2,
                (ys[y as usize] + ys[y as usize + 1] - 1) / 2,
            )
        });
        &native
    } else {
        src
    };
    let explicit = page
        .regions
        .iter()
        .filter(|r| {
            // Automatic Keep on a detected letter preserves its content,
            // not its active background. Interactive decisions set manual.
            let semantic_keep = r.review_choice == Some(crate::model::ReviewChoice::Keep)
                && !r.remove
                && matches!(
                    r.kind,
                    Kind::Alarm | Kind::Status | Kind::Unit | Kind::Interlock
                );
            r.manual || r.kind == Kind::Protect || (r.review_choice.is_some() && !semantic_keep)
        })
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .map(|rect| rect.to_pixel_rect(out.width(), out.height()))
        .collect();
    let mut repair = Repair {
        src,
        out,
        guard,
        explicit,
        frames: Frames::default(),
        xs: &xs,
        ys: &ys,
    };
    // All candidates have a flat edge. One scan avoids per-pixel component maps.
    for y in 1..h - 1 {
        let mut x = 0;
        while x < w {
            let c = repair.pixel(x, y);
            let start = x;
            x += 1;
            while x < w && repair.pixel(x, y) == c {
                x += 1;
            }
            if x - start >= 8 && (c == INK || repair.pixel(start, y - 1) != c) {
                repair.run(start, y, x - start, c);
            } else if x - start <= 6 && crate::experion_theme::is_residual_magenta(c) {
                repair.rail_notch(start, y);
            } else if start > 0
                && x == start + 1
                && (26..=89).contains(&c[0])
                && c[1] > 100
                && c[1] > c[0] + 25
                && c[2] > c[1].saturating_add(12)
            {
                repair.text_edge(start, y, c);
            }
        }
    }
    repair.frames
}

// PDF extraction can repeat every original sample three or four times.
// Measure the lattice from actual changes along each axis, including crops
// and non-square scaling. Paint back through these edges, never rescale the
// output, so the text and lines outside matched features stay untouched.
fn grid(src: &RgbImage) -> (Vec<u32>, Vec<u32>) {
    let (w, h) = src.dimensions();
    if w < 2400 || h < 1200 {
        return ((0..=w).collect(), (0..=h).collect());
    }
    let mut xs = vec![false; w as usize];
    let mut ys = vec![false; h as usize];
    for y in 1..h {
        let mut changed = false;
        for x in (1..w).step_by(3) {
            let p = src.get_pixel(x, y);
            if !changed && src.get_pixel(x, y - 1) != p {
                changed = true;
            }
            if !y.is_multiple_of(3) {
                if changed {
                    break;
                }
                continue;
            }
            for i in x..(x + 3).min(w) {
                if src.get_pixel(i - 1, y) != src.get_pixel(i, y) {
                    xs[i as usize] = true;
                }
            }
        }
        ys[y as usize] = changed;
    }
    (axis(&xs), axis(&ys))
}

fn axis(changes: &[bool]) -> Vec<u32> {
    let mut marks = vec![0];
    marks.extend(
        changes
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(_, flag)| **flag)
            .map(|(i, _)| i as u32),
    );
    marks.push(changes.len() as u32);
    let mut hist = [0; 10];
    for pair in marks.windows(2) {
        let d = (pair[1] - pair[0]) as usize;
        if d < hist.len() {
            hist[d] += 1usize;
        }
    }
    let k = (2..=8).max_by_key(|&d| hist[d] + hist[d + 1]).unwrap();
    let count = hist[k] + hist[k + 1];
    if count < 60 || count * 2 < marks.len() {
        return (0..=changes.len() as u32).collect();
    }
    let pitch = k as f32 + hist[k + 1] as f32 / count as f32;
    let mut edges = vec![0];
    for p in marks.windows(2) {
        let n = (((p[1] - p[0]) as f32 / pitch).round() as u32).max(1);
        for j in 1..=n {
            edges.push(p[0] + ((p[1] - p[0]) * j + n / 2) / n);
        }
    }
    edges
}

#[cfg(test)]
mod tests {
    use super::*;
    const BG: Color = [192; 3];
    fn normalized(src: &RgbImage, canvas: Color, locked: bool) -> RgbImage {
        let (w, h) = src.dimensions();
        let mut out = RgbImage::from_pixel(w, h, Rgb(canvas));
        let guard = GrayImage::new(w, h);
        let mut page = Page::new(
            0,
            "test".into(),
            crate::model::Source::Image("unused".into()),
        );
        if locked {
            page.regions.push(crate::model::Region {
                kind: Kind::Protect,
                rect: page.crop,
                uid: crate::model::new_region_id(),
                text: String::new(),
                number_bbox: None,
                numeric_only: false,
                remove: false,
                manual: true,
                confidence: None,
                independently_confirmed: false,
                removal_requested: false,
                review_choice: None,
            });
        }
        apply(src, &mut out, &guard, &page, &Settings::default());
        out
    }

    #[test]
    fn step_keeps_both_edges_number_and_neutral_ground() {
        let mut src = RgbImage::from_pixel(240, 85, Rgb(BG));
        for y in 15..45 {
            for x in 24..210 {
                let frame = !(26..208).contains(&x) || !(17..43).contains(&y);
                let number = (176..204).contains(&x)
                    && (22..38).contains(&y)
                    && (x == 176 || x == 203 || y == 22 || y == 37);
                let c = if frame || number {
                    STEP
                } else if x == 186 && (26..34).contains(&y) {
                    INK
                } else {
                    DARK
                };
                src.put_pixel(x, y, Rgb(c));
            }
        }
        src.put_pixel(120, 15, Rgb(PIPE));
        let out = normalized(&src, BG, false);
        let mut damaged = out.clone();
        let frames = Frames(vec![(24, 15, 210, 45)], vec![]);
        let crop = Page::new(
            0,
            String::new(),
            crate::model::Source::Image("unused".into()),
        )
        .crop;
        let audit = frames.inspect(&src, &out, crop);
        assert!(audit.checked > 100 && audit.findings.is_empty());
        damaged.put_pixel(180, 22, Rgb(BG));
        assert_eq!(frames.inspect(&src, &damaged, crop).findings[0].1, 1);
        for (x, y) in [(24, 15), (209, 44), (176, 28), (199, 37)] {
            assert_eq!(out.get_pixel(x, y).0, PIPE);
        }
        assert_eq!(out.get_pixel(186, 28).0, INK);
        assert_eq!(out.get_pixel(183, 28).0, BG);
    }

    #[test]
    fn inverse_glyph_and_faint_engraving_keep_polarity() {
        let mut src = RgbImage::from_pixel(100, 60, Rgb(BG));
        for y in 7..22 {
            for x in 8..20 {
                let ink = (10..19).contains(&y)
                    && ((11..=12).contains(&x) || y == 18 && (12..=16).contains(&x));
                src.put_pixel(x, y, Rgb(if ink { [221; 3] } else { DARK }));
            }
        }
        for y in 20..36 {
            for x in 45..77 {
                if x == 45
                    || y == 20
                    || x == 76
                    || y == 35
                    || (24..33).contains(&y) && (48..74).contains(&x) && x % 3 != 0
                {
                    src.put_pixel(x, y, Rgb(EDGE));
                }
            }
        }
        let out = normalized(&src, BG, false);
        assert_eq!(out.get_pixel(11, 15).0, INK);
        assert_eq!(out.get_pixel(15, 14).0, BG);
        assert_eq!(out.get_pixel(49, 25).0, INK);
        assert_eq!(out.get_pixel(45, 20).0, INK);
        assert_eq!(normalized(&src, BG, true).get_pixel(11, 15).0, BG);
    }

    #[test]
    fn lattice_recovers_missing_edges_without_resampling_neighbor() {
        let mut changes = vec![false; 360];
        for i in 0..120 {
            if i != 71 {
                changes[i * 3] = true;
            }
        }
        assert_eq!(axis(&changes), (0..=360).step_by(3).collect::<Vec<_>>());
    }

    #[test]
    fn never_bring_back_an_erased_mode_next_to_bright_value_surface() {
        let mut src = RgbImage::from_pixel(70, 55, Rgb([221; 3]));
        for y in 11..26 {
            for x in 10..23 {
                let ink = (14..=22).contains(&y) && (x == 13 || x == 19);
                src.put_pixel(x, y, Rgb(if ink { [221; 3] } else { DARK }));
            }
        }
        assert_eq!(normalized(&src, BG, false).get_pixel(13, 18).0, BG);
    }

    #[test]
    fn shifted_motor_requires_two_rings_before_lightening_plinth() {
        let mut src = RgbImage::from_pixel(90, 80, Rgb(BG));
        for i in 25..57 {
            src.put_pixel(i, 60, Rgb(INK));
        }
        for i in 27..55 {
            src.put_pixel(i, 59, Rgb(DARK));
        }
        for i in [26, 55] {
            src.put_pixel(i, 59, Rgb(INK));
        }
        for i in 38..42 {
            src.put_pixel(i, 23, Rgb(INK));
        }
        for i in [24, 55] {
            src.put_pixel(i, 39, Rgb(INK));
        }
        assert_eq!(normalized(&src, DARK, false).get_pixel(40, 59).0, DARK);
        for i in [32, 47] {
            src.put_pixel(i, 39, Rgb(INK));
        }
        assert_eq!(normalized(&src, DARK, false).get_pixel(40, 59).0, BG);
    }

    #[test]
    fn rail_notch_requires_support_and_excludes_thicker_overlays() {
        let mut src = RgbImage::from_pixel(64, 50, Rgb(BG));
        for y in [10, 24, 25] {
            for x in 10..48 {
                let c = match x {
                    24..=26 => [255, 0, 255],
                    27 => [194, 87, 194],
                    _ => EDGE,
                };
                src.put_pixel(x, y, Rgb(c));
            }
        }
        let result = normalized(&src, BG, false);
        for x in 24..28 {
            assert_eq!(result.get_pixel(x, 10).0, EDGE);
            assert_eq!(result.get_pixel(x, 24).0, BG);
        }
    }

    #[test]
    fn inverse_proof_rejects_a_missing_glyph_and_a_line_inside_the_box() {
        let frames = Frames(vec![], vec![((3, 4, 14, 17), 192)]);
        let mut src = RgbImage::from_pixel(18, 20, Rgb(DARK));
        let mut out = RgbImage::from_pixel(18, 20, Rgb([192; 3]));
        for y in 6..15 {
            src.put_pixel(6, y, Rgb([221; 3]));
            out.put_pixel(6, y, Rgb(INK));
        }
        assert_eq!(frames.verified_badges(&src, &out).len(), 1);
        out.put_pixel(6, 9, Rgb([192; 3]));
        assert!(frames.verified_badges(&src, &out).is_empty());
        out.put_pixel(6, 9, Rgb(INK));
        src.put_pixel(13, 9, Rgb(PIPE));
        assert!(frames.verified_badges(&src, &out).is_empty());
    }

    #[test]
    fn neighboring_unit_mask_cannot_split_motor_plinth_or_housing_arc() {
        let mut src = RgbImage::from_pixel(80, 80, Rgb(BG));
        for x in 6..38 {
            src.put_pixel(x, 60, Rgb(INK));
        }
        for x in 7..37 {
            src.put_pixel(x, 59, Rgb(if x == 7 || x == 36 { INK } else { DARK }));
        }
        for x in [6, 14, 29, 37] {
            src.put_pixel(x, 39, Rgb(INK));
        }
        for x in 20..24 {
            src.put_pixel(x, 23, Rgb(INK));
        }
        for d in 0u32..=14 {
            let radius = if d == 0 { 6 } else { (15 - d) / 2 };
            for x in 48 - radius..=48 + radius {
                let dark = d == 0
                    || d == 13
                    || x.abs_diff(48) == radius
                    || (x == 48 && (3..=8).contains(&d));
                src.put_pixel(x, 60 - d, Rgb(if dark { INK } else { [229, 178, 35] }));
            }
        }
        src.put_pixel(44, 46, Rgb([210; 3]));
        src.put_pixel(51, 62, Rgb(INK));
        src.put_pixel(56, 57, Rgb(INK));
        let mut out = src.clone();
        let guard = GrayImage::from_fn(80, 80, |x, _| image::Luma([if x >= 22 { 255 } else { 0 }]));
        let coords: Vec<u32> = (0..=80).collect();
        let mut repair = Repair {
            src: &src,
            out: &mut out,
            guard: &guard,
            xs: &coords,
            ys: &coords,
            explicit: Vec::new(),
            frames: Frames::default(),
        };
        repair.motor(6, 60, 32);
        repair.triangle(42, 60, 13);
        for x in 8..36 {
            assert_eq!(out.get_pixel(x, 59).0, BG);
            assert_eq!(out.get_pixel(x, 60).0, INK);
        }
        for i in 0..=5 {
            assert_eq!(out.get_pixel(51 + i, 62 - i).0, INK);
        }
    }

    #[test]
    fn amber_alarm_inside_automatic_unit_box_respects_manual_review_and_neighbor() {
        let mut src = RgbImage::from_pixel(70, 70, Rgb(BG));
        for d in 0u32..=14 {
            let radius = if d == 0 { 6 } else { (15 - d) / 2 };
            for i in 29 - radius..=29 + radius {
                let dark = d == 0
                    || d == 13
                    || i.abs_diff(29) == radius
                    || (i == 29 && (3..=8).contains(&d));
                src.put_pixel(i, 38 - d, Rgb(if dark { INK } else { [229, 178, 35] }));
            }
        }
        for j in 22..42 {
            src.put_pixel(37, j, Rgb(INK));
        }
        let guard = GrayImage::from_pixel(70, 70, image::Luma([255]));
        let coords: Vec<u32> = (0..=70).collect();
        let mut out = src.clone();
        let mut repair = Repair {
            src: &src,
            out: &mut out,
            guard: &guard,
            xs: &coords,
            ys: &coords,
            explicit: vec![(28, 32, 30, 34)],
            frames: Frames::default(),
        };
        repair.triangle(23, 38, 13);
        assert_eq!(repair.out.get_pixel(29, 37).0, [229, 178, 35]);
        repair.explicit.clear();
        repair.triangle(23, 38, 13);
        assert_eq!(repair.out.get_pixel(29, 37).0, BG);
        assert_eq!(repair.out.get_pixel(29, 32).0, BG);
        assert_eq!(repair.out.get_pixel(37, 37).0, INK);
    }

    #[test]
    fn clear_triangle_but_reconnect_pipe_through_its_rim() {
        let mut src = RgbImage::from_pixel(86, 60, Rgb(BG));
        for i in 20..55 {
            for j in 21..=22 {
                src.put_pixel(i, j, Rgb(PIPE));
            }
        }
        for d in 0u32..=14 {
            let radius = if d == 0 { 6 } else { (15 - d) / 2 };
            for i in 36 - radius..=36 + radius {
                let edge = d == 0
                    || d == 13
                    || i.abs_diff(36) == radius
                    || (i == 36 && (3..=8).contains(&d));
                src.put_pixel(i, 22 + d, Rgb(if edge { INK } else { [0, 171, 171] }));
            }
        }
        let out = normalized(&src, BG, false);
        assert_eq!(out.get_pixel(36, 22).0, PIPE);
        assert_eq!(out.get_pixel(36, 28).0, BG);
    }
}

//! Complete a timer mask only when the source contains the expected columns
//! of digits and separate pairs of dots. A dashed lead can itself OCR as "!1".
use super::*;

pub(in crate::processing) struct Plan(Vec<Strip>);

struct Strip {
    left: u32,
    right: u32,
    top: u32,
    paper: Vec<[u8; 3]>,
}

impl Plan {
    pub(in crate::processing) fn capture(img: &RgbImage, page: &Page, settings: &Settings) -> Self {
        let mut strips = Vec::new();
        if !settings.remove_dynamic_status {
            return Self(strips);
        }
        let index = Spatial::new(page.regions.iter().enumerate().map(|(i, r)| (i, r.rect)));
        for timer in page.regions.iter().filter(|r| {
            r.kind == Kind::Status
                && !r.manual
                && r.remove
                && r.confidence.unwrap_or_default() >= 0.98
                && crate::numeric::is_dynamic_timer_text(&r.text)
                && region_is_removable(r, page, settings)
        }) {
            if let Some(strip) = strip(img, page, timer, &index) {
                strips.push(strip);
            }
        }
        Self(strips)
    }

    pub(in crate::processing) fn erase(&self, img: &mut RgbImage, edges: &[(u32, u32)]) {
        for strip in &self.0 {
            for (j, &bg) in strip.paper.iter().enumerate() {
                let y = strip.top + j as u32;
                for x in strip.left..strip.right {
                    if luma(img.get_pixel(x, y).0).saturating_add(7) < luma(bg)
                        && edges.binary_search(&(x, y)).is_err()
                    {
                        img.put_pixel(x, y, Rgb(bg));
                    }
                }
            }
        }
    }
}

fn strip(img: &RgbImage, page: &Page, timer: &Region, index: &Spatial) -> Option<Strip> {
    let text = timer.text.trim();
    if !text.bytes().all(|c| c.is_ascii_digit() || c == b':') {
        return None;
    }
    let (w, h) = img.dimensions();
    let (l, t, r, b) = timer.rect.clipped_local(page.crop)?.to_pixel_rect(w, h);
    let height = b - t;
    if !(16..=100).contains(&height) || !(height..=6 * height).contains(&(r - l)) {
        return None;
    }
    let mut prefix = false;
    let mut suffix = false;
    let mut protected_end = l;
    for i in index.query(timer.rect)? {
        let other = &page.regions[i];
        if other.uid == timer.uid || coverage(other.rect, timer.rect) == 0. {
            continue;
        }
        // An adjacent retained badge may touch the oversized OCR box.
        // It must stay completely outside the final, ink-derived strip.
        let (_, _, end, _) = other.rect.clipped_local(page.crop)?.to_pixel_rect(w, h);
        if end <= l + height / 4 {
            protected_end = protected_end.max(end);
            continue;
        }
        if other.manual || other.review_choice.is_some() || coverage(other.rect, timer.rect) < 0.70
        {
            return None;
        }
        let part = other.text.trim();
        if label_can_yield(other)
            && other.confidence.unwrap_or_default() >= 0.85
            && part
                .strip_prefix('!')
                .is_some_and(|p| p.len() >= 4 && p.contains(':') && text.starts_with(p))
            && (other.rect.x - timer.rect.x).abs() <= timer.rect.w * 0.12
        {
            prefix = true;
        } else if other.kind == Kind::Status
            && other.remove
            && other.independently_confirmed
            && other.confidence.unwrap_or_default() >= 0.95
            && crate::numeric::is_dynamic_timer_text(part)
            && text.ends_with(part)
            && part.len() < text.len()
            && (other.rect.x + other.rect.w - timer.rect.x - timer.rect.w).abs()
                < timer.rect.w * 0.1
        {
            suffix = true;
        } else if !(other.kind == Kind::Value
            && !other.independently_confirmed
            && part == "1"
            && other.confidence.is_some_and(|c| c < 0.35)
            && other.rect.x + other.rect.w <= timer.rect.x + timer.rect.w * 0.2)
        {
            return None;
        }
    }
    // A saturated upper border can bleed into the digit caps. Its red and
    // blue channels remain bright, so require all three channels for ink.
    let magenta = |p: [u8; 3]| p[0].min(p[2]).saturating_sub(p[1]) >= 60;
    let bleed = timer.independently_confirmed
        && (t..t + height / 4).any(|y| (l..r).all(|x| magenta(img.get_pixel(x, y).0)));
    if !(bleed || prefix && suffix) {
        return None;
    }
    let ink = |x, y| img.get_pixel(x, y).0.into_iter().all(|v| v < 140);
    let mut columns = Vec::new();
    let mut x = l;
    while x < r {
        if !(t..b).any(|y| ink(x, y)) {
            x += 1;
            continue;
        }
        let start = x;
        while x < r && (t..b).any(|y| ink(x, y)) {
            x += 1;
        }
        columns.push((start, x));
    }
    let extra = columns.len().checked_sub(text.len())?;
    if extra > 2 || (extra != 0 && !prefix) {
        return None;
    }
    let glyphs = &columns[extra..];
    let mut top = b;
    let mut bottom = t;
    for (&(a, c), ch) in glyphs.iter().zip(text.bytes()) {
        let occupied = |y| (a..c).any(|i| ink(i, y));
        let first = (t..b).find(|&y| occupied(y))?;
        let end = (t..b).rev().find(|&y| occupied(y))? + 1;
        if ch == b':' {
            let gap = height / 6;
            if c - a > height / 4
                || end - first < height / 3
                || (first + gap..end - gap).any(occupied)
            {
                return None;
            }
        } else if !(height / 5..=height * 3 / 4).contains(&(c - a))
            || !(height / 2..=height * 9 / 10).contains(&(end - first))
            || !(first..end).all(occupied)
        {
            return None;
        }
        top = top.min(first);
        bottom = bottom.max(end);
    }
    let left = glyphs.first()?.0.saturating_sub(height / 8).max(l);
    let right = (glyphs.last()?.1 + height / 8).min(r);
    if left < protected_end
        || top <= t
        || bottom >= b
        || (extra > 0 && columns[extra - 1].1 + 1 >= left)
    {
        return None;
    }
    // Do not paint through a rule, another character or an enclosed field.
    let blank = |p: [u8; 3]| px_sat(p) < 32 && (172..=212).contains(&luma(p));
    if !(left..right).all(|i| blank(img.get_pixel(i, b - 1).0))
        || (!bleed && !(left..right).all(|i| blank(img.get_pixel(i, top - 1).0)))
    {
        return None;
    }
    let mut samples: Vec<_> = (left..right)
        .map(|i| luma(img.get_pixel(i, b - 1).0))
        .collect();
    samples.sort_unstable();
    let canvas = [samples[samples.len() / 2]; 3];
    let top = top
        .saturating_sub(if bleed { height / 12 } else { 0 })
        .max(t);
    let mut paper = Vec::new();
    for y in top..(bottom + height / 12).min(b) {
        // Match the light shoulders on each row of a tinted fringe. Keep
        // the continuous border itself and all source-proved edges intact.
        let bg = if bleed {
            let mut row: Vec<_> = (left..right).map(|i| img.get_pixel(i, y).0).collect();
            row.sort_unstable_by_key(|&p| luma(p));
            let sample = row[row.len() * 4 / 5];
            if magenta(sample) {
                // The border cleanup owns the original colour samples. Do
                // not copy their alarm colour into newly filled pixels.
                [luma(sample); 3]
            } else {
                canvas
            }
        } else {
            canvas
        };
        paper.push(bg);
    }
    Some(Strip {
        left,
        right,
        top,
        paper,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(kind: Kind, text: &str, x: u32, width: u32) -> Region {
        Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: x as f32 / 512.,
                y: 80. / 256.,
                w: width as f32 / 512.,
                h: 40. / 256.,
            },
            manual: false,
            remove: kind == Kind::Status,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.999),
            independently_confirmed: kind == Kind::Status,
            removal_requested: false,
            review_choice: None,
        }
    }

    fn paint(img: &mut RgbImage, x: u32, y: u32, width: u32, height: u32, tone: [u8; 3]) {
        for j in y..y + height {
            for i in x..x + width {
                img.put_pixel(i, j, Rgb(tone));
            }
        }
    }

    fn fixture() -> (Page, RgbImage, Settings) {
        let page = Page::new(
            0,
            "timer".into(),
            crate::model::Source::Image("unused".into()),
        );
        (
            page,
            RgbImage::from_pixel(512, 256, Rgb([192; 3])),
            Settings::default().operational(),
        )
    }

    #[test]
    fn timer_fragments_yield_only_after_dashed_signal_and_outside_kept_badge() {
        let (mut page, mut img, settings) = fixture();
        let mut full = region(Kind::Status, "01:00:00", 80, 180);
        full.independently_confirmed = false;
        let mut weak = region(Kind::Value, "1", 78, 26);
        weak.confidence = Some(0.21);
        let mut badge = region(Kind::Status, "ASUO", 20, 63);
        badge.choose(crate::model::ReviewChoice::Keep);
        page.regions = vec![
            full,
            region(Kind::Label, "!01:0", 78, 95),
            region(Kind::Status, "00:00", 160, 100),
            weak,
            badge,
        ];
        paint(&mut img, 80, 70, 3, 60, [95; 3]);
        for y in [58, 84, 110] {
            paint(&mut img, 92, y, 3, 20, [95; 3]);
        }
        let expected = img.clone();
        for x in [110, 130, 160, 180, 210, 230] {
            paint(&mut img, x, 86, 12, 27, [79; 3]);
        }
        for x in [150, 200] {
            for y in [90, 110] {
                paint(&mut img, x, y, 4, 3, [103; 3]);
            }
        }
        let plan = Plan::capture(&img, &page, &settings);
        let mut cleaned = img.clone();
        plan.erase(&mut cleaned, &[]);
        assert!(cleaned == expected);
        page.regions[1].text = "!03:0".into();
        assert!(Plan::capture(&img, &page, &settings).0.is_empty());
        page.regions[1].text = "!01:0".into();
        page.regions.push(region(Kind::Unit, "s", 120, 12));
        assert!(Plan::capture(&img, &page, &settings).0.is_empty());
        page.regions.pop();
        page.regions[1].choose(crate::model::ReviewChoice::Keep);
        assert!(Plan::capture(&img, &page, &settings).0.is_empty());
    }

    #[test]
    fn tinted_timer_caps_do_not_reintroduce_magenta_or_cut_the_continuous_rail() {
        let (mut page, mut img, settings) = fixture();
        page.regions.push(region(Kind::Status, "01:30", 80, 88));
        paint(&mut img, 40, 80, 200, 10, [212, 80, 212]);
        paint(&mut img, 40, 90, 200, 2, [215, 145, 215]);
        let mut expected = img.clone();
        for x in [86, 105, 130, 149] {
            paint(&mut img, x, 90, 12, 2, [154, 84, 154]);
            paint(&mut expected, x, 90, 12, 2, [luma([215, 145, 215]); 3]);
            paint(&mut img, x, 92, 12, 21, [79; 3]);
        }
        for y in [96, 110] {
            paint(&mut img, 120, y, 3, 3, [99; 3]);
        }
        let mut crossing = img.clone();
        paint(&mut crossing, 63, 102, 145, 2, [80; 3]);
        assert!(Plan::capture(&crossing, &page, &settings).0.is_empty());
        let plan = Plan::capture(&img, &page, &settings);
        expected.put_pixel(87, 96, Rgb([79; 3]));
        plan.erase(&mut img, &[(87, 96)]);
        assert!(img == expected);
    }
}

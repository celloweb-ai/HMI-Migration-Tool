//! Complete a timer mask only when the source contains the expected columns
//! of digits and separate pairs of dots. A dashed lead can itself OCR as "!1".
use super::*;
use crate::domain_profile::{is_suo, MOS};

pub(in crate::processing) struct Plan(Vec<Strip>, Vec<(u32, u32, u8)>);

struct Strip {
    left: u32,
    right: u32,
    top: u32,
    paper: Vec<[u8; 3]>,
}

impl Plan {
    pub(in crate::processing) fn capture(img: &RgbImage, page: &Page, settings: &Settings) -> Self {
        let mut strips = Vec::new();
        let mut rims = Vec::new();
        if !settings.remove_dynamic_status {
            return Self(strips, rims);
        }
        let index = Spatial::new(page.regions.iter().enumerate().map(|(i, r)| (i, r.rect)));
        for label in page.regions.iter().filter(|r| {
            r.kind == Kind::Label && r.text.strip_suffix(MOS).is_some_and(|s| s.ends_with(' '))
        }) {
            if let Some(strip) = timer_before_mos(img, page, label, settings) {
                strips.push(strip);
            }
        }
        for timer in page.regions.iter().filter(|r| {
            r.kind == Kind::Status
                && !r.manual
                && r.remove
                && r.confidence.unwrap_or_default() >= 0.98
                && crate::numeric::is_dynamic_timer_text(&r.text)
                && region_is_removable(r, page, settings)
        }) {
            if let Some(points) = limit_rim(img, page, timer) {
                rims.extend(points);
            }
            if let Some(strip) = strip(img, page, timer, &index) {
                strips.push(strip);
            }
        }
        Self(strips, rims)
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
        for &(x, y, tone) in &self.1 {
            if edges.binary_search(&(x, y)).is_err()
                && luma(img.get_pixel(x, y).0) > tone.saturating_add(7)
            {
                img.put_pixel(x, y, Rgb([tone; 3]));
            }
        }
    }
}

// The top padding of a timer may straddle a lower limit-field rim. The
// unit protects its left half. Only continue the exact source strokes that
// cross the entire timer, before any digit, with a separate HH/LL badge.
fn limit_rim(img: &RgbImage, page: &Page, timer: &Region) -> Option<Vec<(u32, u32, u8)>> {
    if !timer.independently_confirmed || timer.text.trim().len() != 5 {
        return None;
    }
    let (w, h) = img.dimensions();
    let local = |q: &Region| {
        q.rect
            .clipped_local(page.crop)
            .map(|a| a.to_pixel_rect(w, h))
    };
    let (x, t, r, b) = local(timer)?;
    let g = b - t;
    if !(24..=72).contains(&g) || x < g || !(g * 3 / 2..=g * 3).contains(&(r - x)) {
        return None;
    }
    let red = |i, j| {
        let [a, c, d] = img.get_pixel(i, j).0;
        a >= 120 && a > c.max(d).saturating_add(45)
    };
    let complete = |j| (x - g..r).all(|i| red(i, j));
    let n = (t..t + g / 4).take_while(|&j| complete(j)).count() as u32;
    if !(3..=g / 6).contains(&n) {
        return None;
    }
    let mut unit = None;
    let mut alarm = false;
    for q in &page.regions {
        if q.uid == timer.uid {
            continue;
        }
        let Some((u, y, e, d)) = local(q) else {
            continue;
        };
        if q.kind == Kind::Unit
            && !q.manual
            && !q.remove
            && q.independently_confirmed
            && crate::numeric::is_known_unit(q.text.trim())
            && u < x
            && x < e
            && e < r
            && d.abs_diff(t) <= g / 3
            && (g..=3 * g).contains(&t.saturating_sub(y))
        {
            if unit.replace(e).is_some() {
                return None;
            }
        } else if q.kind == Kind::Alarm
            && !q.manual
            && !q.remove
            && matches!(q.text.trim(), "HH" | "LL")
            && q.confidence.unwrap_or_default() >= 0.9
            && (r..=r + g).contains(&u)
            && (t.saturating_sub(g / 2)..=t + g / 6).contains(&d)
        {
            alarm = true;
        } else if u < r && e > x && y < t + n && d > t {
            return None;
        }
    }
    if !alarm {
        return None;
    }
    let start = unit? - 1;
    if !(x..r)
        .any(|i| (t + g / 3..b - g / 6).any(|j| img.get_pixel(i, j).0.into_iter().all(|c| c < 135)))
    {
        return None;
    }
    Some(
        (t..t + n)
            .flat_map(|y| (start..r).map(move |i| (i, y, luma(img.get_pixel(i, y).0))))
            .collect(),
    )
}

// A compressed timer and the faded MOS badge can share one OCR box.
// Only the four digit silhouettes and the two colon marks are removable.
fn timer_before_mos(
    img: &RgbImage,
    page: &Page,
    label: &Region,
    settings: &Settings,
) -> Option<Strip> {
    let word = label.text.strip_suffix(MOS)?.strip_suffix(' ')?;
    if label.manual
        || label.review_choice.is_some()
        || label.removal_requested
        || label.remove
        || label.confidence? < 0.95
        || word.len() != 5
        || !crate::numeric::is_dynamic_timer_text(word)
    {
        return None;
    }
    let (w, h) = img.dimensions();
    let local = |r: &Region| {
        r.rect
            .clipped_local(page.crop)
            .map(|a| a.to_pixel_rect(w, h))
    };
    let (x, t, r, b) = local(label)?;
    let g = b - t;
    if !(24..=72).contains(&g) || !(4 * g..=6 * g).contains(&(r - x)) {
        return None;
    }
    let mut beside = false;
    let mut peers = 0;
    for q in &page.regions {
        if q.uid == label.uid {
            continue;
        }
        let Some((u, y, e, d)) = local(q) else {
            continue;
        };
        if u < r && e > x && y < b && d > t {
            return None;
        }
        if q.manual || q.kind != Kind::Status || q.confidence.unwrap_or_default() < 0.95 {
            continue;
        }
        if q.independently_confirmed
            && is_suo(q.text.trim())
            && e <= x
            && e + 2 * g >= x
            && (y + d).abs_diff(t + b) < g / 2
        {
            beside = true;
        }
        if q.remove
            && q.independently_confirmed
            && crate::numeric::is_dynamic_timer_text(&q.text)
            && region_is_removable(q, page, settings)
            && u.abs_diff(x) < g
            && (g..=30 * g).contains(&y.abs_diff(t))
        {
            peers += 1;
        }
    }
    if !beside || peers < 2 {
        return None;
    }
    let lum = |i, j| luma(img.get_pixel(i, j).0);
    let top = t + g / 8;
    let bottom = b - g / 10;
    let mut runs = Vec::new();
    let mut i = x;
    let dark = |i| (top..bottom).any(|j| lum(i, j) < 120);
    while i < r {
        if !dark(i) {
            i += 1;
            continue;
        }
        let start = i;
        while i < r && dark(i) {
            i += 1;
        }
        let occupied = |j| (start..i).any(|u| lum(u, j) < 120);
        let first = (top..bottom).find(|&j| occupied(j))?;
        let end = (top..bottom).rev().find(|&j| occupied(j))? + 1;
        if !(g / 5..=g / 2).contains(&(i - start))
            || !(g / 2..=g * 3 / 4).contains(&(end - first))
            || !(first..end).all(occupied)
        {
            return None;
        }
        runs.push((start, i));
    }
    let &[(first, _), (_, left), (right, _), (_, last)] = runs.as_slice() else {
        return None;
    };
    if !(g / 6..=g / 3).contains(&(right - left))
        || first < x + g / 8
        || last + 2 * g >= r
        || !(g * 3 / 2..=g * 5 / 2).contains(&(last - first))
    {
        return None;
    }
    let center = (left + right) / 2;
    let dot = |j| (center - 1..=center + 1).any(|i| lum(i, j) < 165);
    let mid = (t + b) / 2;
    if !(top..mid - g / 8).any(dot)
        || !(mid + g / 8..bottom).any(dot)
        || (mid - g / 12..=mid + g / 12).any(dot)
    {
        return None;
    }
    let (l, end) = (first - g / 8, last + g / 8);
    let paper = |i, j, low| (low..=214).contains(&lum(i, j));
    if !(l..end).all(|i| paper(i, top + 1, 170) && paper(i, bottom - 1, 170))
        || !(top..bottom).all(|j| paper(l, j, 160) && paper(end, j, 160))
    {
        return None;
    }
    let mut bg: Vec<_> = (l..end).map(|i| lum(i, bottom - 1)).collect();
    let half = bg.len() / 2;
    let tone = *bg.select_nth_unstable(half).1;
    Some(Strip {
        left: l,
        right: end,
        top: top + 2,
        paper: vec![[tone; 3]; (bottom - top - 3) as usize],
    })
}

// Deduplication can remove an OCR suffix such as "00:00". In that case
// require a separate dashed lead. Its middle dash and both neighbours
// must share the entire narrow column, with two complete, regular gaps.
fn dashed_lead(img: &RgbImage, (l, r): (u32, u32), top: u32, bottom: u32) -> bool {
    let height = bottom - top;
    if !(2..=height / 6).contains(&(r - l))
        || top < height / 2
        || bottom + height / 2 > img.height()
    {
        return false;
    }
    let start = top - height / 2;
    let end = bottom + height / 2;
    let dark = |x, y| img.get_pixel(x, y).0.into_iter().all(|c| c < 140);
    let mut segments = Vec::new();
    let mut y = start;
    while y < end {
        if !dark(l, y) {
            y += 1;
            continue;
        }
        let first = y;
        while y < end && dark(l, y) {
            y += 1;
        }
        segments.push((first, y));
    }
    let &[(a, b), (c, d), (e, f)] = segments.as_slice() else {
        return false;
    };
    let middle = (top + bottom) / 2;
    a < top
        && f > bottom
        && c <= middle
        && d > middle
        && b - a >= height / 5
        && f - e >= height / 5
        && (height / 2..=height * 4 / 5).contains(&(d - c))
        && (height / 10..=height / 4).contains(&(c - b))
        && (c - b).abs_diff(e - d) <= 1
        && (l + 1..r).all(|x| (start..end).all(|j| dark(x, j) == dark(l, j)))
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
    let mut weak_one = false;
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
        } else if other.kind == Kind::Value
            && !other.independently_confirmed
            && part == "1"
            && other.confidence.is_some_and(|c| c < 0.35)
            && other.rect.x + other.rect.w <= timer.rect.x + timer.rect.w * 0.2
        {
            weak_one = true;
        } else {
            return None;
        }
    }
    // A saturated upper border can bleed into the digit caps. Its red and
    // blue channels remain bright, so require all three channels for ink.
    let magenta = |p: [u8; 3]| p[0].min(p[2]).saturating_sub(p[1]) >= 60;
    let bleed = timer.independently_confirmed
        && (t..t + height / 4).any(|y| (l..r).all(|x| magenta(img.get_pixel(x, y).0)));
    let dashed_candidate = prefix
        && weak_one
        && timer.confidence.is_some_and(|v| v >= 0.99)
        && text.len() == 8
        && text.as_bytes()[2] == b':'
        && text.as_bytes()[5] == b':'
        && text.bytes().filter(|&v| v == b':').count() == 2;
    if !(bleed || prefix && suffix || dashed_candidate) {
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
    if !bleed && !suffix {
        if extra == 0 {
            return None;
        }
        let lead = columns[extra - 1];
        if columns[extra].0 - lead.1 < height / 5 || !dashed_lead(img, lead, t, b) {
            return None;
        }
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
    fn timer_padding_restores_only_a_complete_limit_rim_in_gray() {
        let (mut page, mut source, settings) = fixture();
        let mut unit = region(Kind::Unit, "bar g", 160, 78);
        unit.independently_confirmed = true;
        unit.rect.y = 20. / 256.;
        unit.rect.h = 67. / 256.;
        let mut alarm = region(Kind::Alarm, "HH", 300, 40);
        alarm.rect.y = 35. / 256.;
        page.regions = vec![region(Kind::Status, "01:30", 200, 88), unit, alarm];
        paint(&mut source, 135, 80, 158, 4, [192, 96, 86]);
        paint(&mut source, 211, 90, 15, 23, [80; 3]);
        let mut output = source.clone();
        paint(&mut output, 237, 80, 51, 40, [192; 3]);
        paint(&mut output, 211, 90, 15, 23, [192; 3]);
        let mut expected = output.clone();
        paint(&mut expected, 237, 80, 51, 4, [luma([192, 96, 86]); 3]);
        Plan::capture(&source, &page, &settings).erase(&mut output, &[]);
        assert!(output == expected);
        for case in 0..7 {
            let mut test = page.clone();
            let mut image = source.clone();
            match case {
                0 => test.regions[1].independently_confirmed = false,
                1 => test.regions[2].text = "H".into(),
                2 => test.regions[0].choose(crate::model::ReviewChoice::Keep),
                3 => paint(&mut image, 188, 80, 1, 4, [192; 3]),
                4 => paint(&mut image, 135, 80, 158, 10, [192, 96, 86]),
                5 => test.regions.push(region(Kind::Protect, "", 250, 12)),
                _ => paint(&mut image, 211, 90, 15, 23, [192; 3]),
            }
            assert!(
                Plan::capture(&image, &test, &settings).1.is_empty(),
                "case {case}"
            );
        }
    }

    #[test]
    fn grouped_timer_needs_badge_peers_digits_and_colon_and_keeps_mos() {
        let (mut page, mut source, settings) = fixture();
        let mut badge = region(Kind::Status, "MSUO", 80, 98);
        badge.review_choice = Some(crate::model::ReviewChoice::Keep);
        badge.remove = false;
        let mut first = region(Kind::Status, "01:30", 200, 88);
        first.rect.y = 16. / 256.;
        let mut second = region(Kind::Status, "01:30", 200, 88);
        second.rect.y = 148. / 256.;
        page.regions = vec![
            region(Kind::Label, "00:26 MOS", 200, 192),
            badge,
            first,
            second,
        ];
        paint(&mut source, 320, 90, 49, 20, [160; 3]);
        let expected = source.clone();
        for x in [214, 229, 251, 266] {
            paint(&mut source, x, 88, 12, 24, [75; 3]);
        }
        for y in [92, 107] {
            paint(&mut source, 245, y, 3, 3, [146; 3]);
        }
        let mut output = source.clone();
        Plan::capture(&source, &page, &settings).erase(&mut output, &[]);
        assert!(output == expected);
        for case in 0..8 {
            let mut test = page.clone();
            let mut img = source.clone();
            match case {
                0 => test.regions[0].manual = true,
                1 => test.regions[0].choose(crate::model::ReviewChoice::Keep),
                2 => {
                    test.regions.remove(2);
                }
                3 => {
                    test.regions.remove(1);
                }
                4 => paint(&mut img, 245, 92, 3, 3, [192; 3]),
                5 => paint(&mut img, 251, 88, 12, 24, [192; 3]),
                6 => test.regions.push(region(Kind::Unit, "s", 210, 16)),
                _ => test.regions[0].text = "00:26 TAG".into(),
            }
            assert!(
                Plan::capture(&img, &test, &settings).0.is_empty(),
                "case {case}"
            );
        }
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
        // The same complete source must still work when OCR has pruned
        // its duplicate suffix. No change to the badge or the dashed lead.
        let mut pruned = page.clone();
        pruned.regions.remove(2);
        let mut output = img.clone();
        Plan::capture(&img, &pruned, &settings).erase(&mut output, &[]);
        assert_eq!(output, expected);
        for case in 0..8 {
            let mut test = pruned.clone();
            let mut source = img.clone();
            match case {
                0 => paint(&mut source, 92, 58, 3, 72, [95; 3]),
                1 => paint(&mut source, 92, 58, 3, 20, [192; 3]),
                2 => paint(&mut source, 150, 90, 4, 3, [192; 3]),
                3 => paint(&mut source, 180, 86, 12, 27, [192; 3]),
                4 => test.regions[2].confidence = Some(0.9),
                5 => test.regions[1].choose(crate::model::ReviewChoice::Keep),
                6 => test.regions.push(region(Kind::Unit, "s", 120, 12)),
                _ => test.regions[1].text = "!03:0".into(),
            }
            assert!(
                Plan::capture(&source, &test, &settings).0.is_empty(),
                "case {case}"
            );
        }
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

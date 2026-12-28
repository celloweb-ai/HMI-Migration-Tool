//! A vertical signal may cross the last digit of a short timer. Require
//! repeated, equal gaps and identical evidence across the full stroke.
use super::*;

pub(super) fn capture(src: &RgbImage, rect: BoxN, text: &str) -> Option<Reference> {
    if !matches!(
        text.as_bytes(),
        [b'0'..=b'9', b'0'..=b'9', b':', b'0'..=b'5', b'0'..=b'9']
    ) {
        return None;
    }
    let bounds @ (x, y, r, b) = rect.to_pixel_rect(src.width(), src.height());
    let (w, h) = (r - x, b - y);
    if !(24..=80).contains(&h) || !(2 * h..=7 * h / 2).contains(&w) || b + h / 2 > src.height() {
        return None;
    }
    let pixel = |i, j| src.get_pixel(i, j).0;
    let first = (x..r).find(|&i| pixel(i, y) == [95; 3])?;
    let end = (first..r).find(|&i| pixel(i, y) != [95; 3])?;
    if !(2..=h / 6).contains(&(end - first)) || r - end > h / 3 {
        return None;
    }
    let mut gaps = Vec::new();
    let mut gap = 0;
    let mut overprinted = false;
    for j in y..b + h / 2 {
        let sample = pixel(first, j);
        if !(first..end).all(|i| pixel(i, j) == sample) {
            return None;
        }
        if sample == [192; 3] {
            gap += 1;
            continue;
        }
        if sample != [95; 3] {
            // Quantized glyph coverage on the 95-gray stroke. Solid black
            // junctions or any unknown palette cannot be reconstructed.
            if j >= b || !matches!(sample, [51, 51, 51] | [73, 73, 73] | [82, 82, 82]) {
                return None;
            }
            overprinted = true;
        }
        if gap > 0 {
            gaps.push((j, gap));
            gap = 0;
        }
    }
    let &[(a, ga), (c, gc)] = gaps.as_slice() else {
        return None;
    };
    if gap > 0
        || !overprinted
        || ga != gc
        || !(h / 10..=h / 4).contains(&ga)
        || !(h / 2..=h).contains(&(c - a))
    {
        return None;
    }
    let mut flat = 0;
    let mut ink = 0;
    for i in (x..first).chain(end..r) {
        for j in y..b {
            let [k, m, n] = pixel(i, j);
            if k == 192 && k == m && k == n {
                flat += 1;
            } else if i >= end || k != m || k != n || k > 192 || k == 95 {
                return None;
            } else if k == 0 {
                ink += 1;
            }
        }
    }
    if flat * 2 < w * h || ink < h {
        return None;
    }
    // Include the original gaps in the audit. A later fill that connects
    // them must fail the same check as a lost signal or a leftover digit.
    let mut external_color = vec![false; (w * h) as usize];
    let mut descenders = Vec::new();
    for i in first..end {
        for j in y..b {
            external_color[((j - y) * w + i - x) as usize] = true;
            let tone = if pixel(i, j) == [192; 3] { 192 } else { 95 };
            descenders.push((i, j, [tone; 3]));
        }
    }
    Some(Reference {
        bounds,
        background: [192; 3],
        external_color,
        descenders,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erased_short_timer_keeps_both_dashes_and_audits_the_gaps() {
        let mut source = RgbImage::from_pixel(256, 128, Rgb([192; 3]));
        let area = BoxN {
            x: 64. / 256.,
            y: 32. / 128.,
            w: 106. / 256.,
            h: 40. / 128.,
        };
        for i in 70..161 {
            for j in 39..65 {
                if (i - 70) % 20 < 5 {
                    source.put_pixel(i, j, Rgb([0; 3]));
                }
            }
        }
        for i in 161..165 {
            for j in 32..92 {
                let tone = match j {
                    42..48 | 72..78 => 192,
                    39..42 | 54..60 => 51,
                    _ => 95,
                };
                source.put_pixel(i, j, Rgb([tone; 3]));
            }
        }
        let frame = Reference::capture(&source, area, "00:15").unwrap();
        assert!(frame.remaining(&source));
        let mut end = source.clone();
        frame.erase(&mut end, &[], &[], &[]);
        assert!(!frame.remaining(&end));
        for j in 32..92 {
            let tone = if (42..48).contains(&j) || (72..78).contains(&j) {
                192
            } else {
                95
            };
            assert_eq!(end.get_pixel(162, j).0, [tone; 3]);
        }
        end.put_pixel(162, 44, Rgb([95; 3]));
        assert!(frame.remaining(&end));
        assert!(capture(&source, area, "00:99").is_none());
        source.put_pixel(163, 55, Rgb([0; 3]));
        assert!(capture(&source, area, "00:15").is_none());
        for i in 161..165 {
            for j in 32..92 {
                source.put_pixel(i, j, Rgb([95; 3]));
            }
        }
        assert!(capture(&source, area, "00:15").is_none());
    }
}

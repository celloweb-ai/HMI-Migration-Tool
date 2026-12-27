//! A framed engineering note can be printed white on solid red. Recover
//! glyph coverage from the non-red channels without re-typesetting the note.
use super::*;
use crate::model::Region;

pub(in crate::processing) fn normalize(
    src: &RgbImage,
    out: &mut RgbImage,
    guard: &GrayImage,
    page: &Page,
) {
    let (w, h) = src.dimensions();
    if out.dimensions() != (w, h) || guard.dimensions() != (w, h) {
        return;
    }
    let printed = |r: &Region| {
        r.kind == Kind::Label
            && !r.manual
            && !r.remove
            && !r.removal_requested
            && r.review_choice.is_none()
            && r.text.chars().filter(|c| c.is_alphabetic()).count() >= 12
    };
    let mut visited = Vec::new();
    for seed in page.regions.iter().filter(|r| printed(r)).take(256) {
        let Some(rect) = seed.rect.clipped_local(page.crop) else {
            continue;
        };
        let (l, t, r, b) = rect.to_pixel_rect(w, h);
        let (x, y) = ((l + r) / 2, (t + b) / 2);
        let glyph = b - t;
        if !(12..=96).contains(&glyph)
            || r - l < 10 * glyph
            || visited
                .iter()
                .any(|&(a, b, c, d)| x >= a && x < c && y >= b && y < d)
        {
            continue;
        }
        let print_plane = |i, j| {
            let [red, g, blue] = src.get_pixel(i, j).0;
            red == 255 && g == blue
        };
        if !print_plane(x, y) {
            continue;
        }
        let Some(a) = (x.saturating_sub(32 * glyph)..x)
            .rev()
            .find(|&i| !print_plane(i, y))
        else {
            continue;
        };
        let Some(c) = (x..w.min(x + 32 * glyph)).find(|&i| !print_plane(i, y)) else {
            continue;
        };
        let Some(top) = (y.saturating_sub(12 * glyph)..y)
            .rev()
            .find(|&j| !print_plane(x, j))
        else {
            continue;
        };
        let Some(d) = (y..h.min(y + 12 * glyph)).find(|&j| !print_plane(x, j)) else {
            continue;
        };
        if c - a < 2 * (d - top) || d - top < 3 * glyph || (c - a) * (d - top) > 1_048_576 {
            continue;
        }
        if visited.len() >= 8 {
            break;
        }
        visited.push((a, top, c, d));
        let black = |i, j| src.get_pixel(i, j).0 == [0; 3];
        if !(a + 1..c).all(|i| black(i, top) && black(i, d))
            || !(top + 1..d).all(|j| black(a, j) && black(c, j))
        {
            continue;
        }
        let mut lines = Vec::new();
        let veto = page.regions.iter().any(|region| {
            let Some(local) = region.rect.clipped_local(page.crop) else {
                return false;
            };
            let (i, j, u, v) = local.to_pixel_rect(w, h);
            if i >= c || j >= d || u <= a + 1 || v <= top + 1 {
                return false;
            }
            if !printed(region) || i <= a || j <= top || u > c || v > d {
                return true;
            }
            if (j..v).any(|row| (i..u).any(|col| src.get_pixel(col, row)[1] == 255)) {
                lines.push((j + v) / 2);
            }
            false
        });
        lines.sort_unstable();
        lines.dedup_by(|a, b| a.abs_diff(*b) < glyph / 2);
        if veto || lines.len() < 3 {
            continue;
        }
        let mut red = 0;
        if (top + 1..d).any(|j| {
            (a + 1..c).any(|i| {
                red += u32::from(src.get_pixel(i, j)[1] == 0);
                !print_plane(i, j) || guard.get_pixel(i, j)[0] != 0
            })
        }) || red * 2 < (c - a) * (d - top)
        {
            continue;
        }
        for j in top + 1..d {
            for i in a + 1..c {
                let coverage = src.get_pixel(i, j)[1];
                let gray = ((u32::from(255 - coverage) * 221 + 127) / 255) as u8;
                out.put_pixel(i, j, Rgb([gray; 3]));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reversed_note_preserves_ink_coverage_black_frame_and_protections() {
        let mut src = RgbImage::from_pixel(600, 250, Rgb([192; 3]));
        let mut page = Page::new(
            0,
            "note".into(),
            crate::model::Source::Image("unused".into()),
        );
        for y in 39..151 {
            for x in 39..561 {
                src.put_pixel(
                    x,
                    y,
                    Rgb(if x == 39 || x == 560 || y == 39 || y == 150 {
                        [0; 3]
                    } else {
                        [255, 0, 0]
                    }),
                );
            }
        }
        for y in [50, 80, 110] {
            page.regions.push(
                serde_json::from_value(serde_json::json!({
                    "kind":"Label","text":"ENGINEERING REFERENCE","confidence":0.99,"remove":false,
                    "rect":{"x":0.1,"y":y as f32/250.,"w":0.8,"h":0.08}
                }))
                .unwrap(),
            );
            for x in (70..520).step_by(12) {
                src.put_pixel(x, y + 5, Rgb([255; 3]));
                src.put_pixel(x + 1, y + 5, Rgb([255, 127, 127]));
            }
        }
        let mut guard = GrayImage::new(600, 250);
        let mut out = src.clone();
        normalize(&src, &mut out, &guard, &page);
        assert_eq!(out.get_pixel(70, 55).0, [0; 3]);
        assert_eq!(out.get_pixel(71, 55).0, [111; 3]);
        assert_eq!(out.get_pixel(72, 55).0, [221; 3]);
        assert_eq!(out.get_pixel(39, 55), src.get_pixel(39, 55));
        // A direct pass alone would miss the order of semantic protection
        // and tone correction in the full pipeline.
        let (result, _) = crate::processing::clean_with_trace(
            &image::DynamicImage::ImageRgb8(src.clone()),
            &page,
            &Settings::default(),
            |_, _| {},
        );
        assert_eq!(result.get_pixel(70, 55).0, [0; 3]);
        assert_eq!(result.get_pixel(72, 55).0, [221; 3]);
        assert_eq!(result.get_pixel(39, 55), src.get_pixel(39, 55));
        guard.put_pixel(109, 50, image::Luma([255]));
        let mut protected = src.clone();
        normalize(&src, &mut protected, &guard, &page);
        assert_eq!(protected, src);
        guard.put_pixel(109, 50, image::Luma([0]));
        page.regions[1].kind = Kind::Unit;
        normalize(&src, &mut protected, &guard, &page);
        assert_eq!(protected, src);
    }
}

//! A unit's OCR box may include only the final C or miss the left loop
//! of %. Verify that prefix on the aligned source, not on the removal mask.
use super::*;

#[derive(Default)]
struct Stroke {
    left: u32,
    right: u32,
    top: u32,
    bottom: u32,
    source: u32,
    erased: u32,
}

pub(super) fn lost_prefix(
    before: &RgbImage,
    after: &RgbImage,
    page: &Page,
    geometry: &ImageGeometry,
    unit: &Region,
    rect: BoxN,
) -> bool {
    let percent = unit.text.trim() == "%";
    if unit.manual
        || !unit.independently_confirmed
        || !unit.confidence.is_some_and(|p| p >= 0.90)
        || before.dimensions() != after.dimensions()
        || (!percent
            && !unit
                .text
                .split_whitespace()
                .collect::<String>()
                .eq_ignore_ascii_case("DegC"))
    {
        return false;
    }
    let (w, h) = before.dimensions();
    let bounds = |b: BoxN| {
        [
            b.x * w as f32,
            b.y * h as f32,
            (b.x + b.w) * w as f32,
            (b.y + b.h) * h as f32,
        ]
        .map(|v| v.round() as u32)
    };
    let [x, y, r, b] = bounds(rect);
    if r > w || b > h || x >= r || y >= b || !(12..=120).contains(&(b - y)) {
        return false;
    }
    let mut neighbors = page.regions.iter().filter_map(|v| {
        if v.kind != Kind::Value
            || v.manual
            || !v.independently_confirmed
            || !v.authorized_for_removal()
            || !v.confidence.is_some_and(|p| p >= 0.90)
        {
            return None;
        }
        let [l, t, end, base] = bounds(geometry.map_rect(v.effective_numeric_rect())?);
        (l < x && x.abs_diff(end) <= (b - y) / 3 && (y + b).abs_diff(t + base) <= (b - y) / 2)
            .then_some((v.text.trim(), l, y.max(t), b.min(base)))
    });
    let Some((text, l, t, d)) = neighbors.next() else {
        return false;
    };
    if neighbors.next().is_some()
        || !(1..=6).contains(&text.len())
        || !text.bytes().all(|c| c.is_ascii_digit())
        || (percent && text != "0")
        || t >= d
        || r - l > 12 * (d - t)
    {
        return false;
    }
    let mut runs: Vec<Stroke> = Vec::new();
    for i in l..r {
        for j in t..d {
            let source = luma(before.get_pixel(i, j).0);
            let target = luma(after.get_pixel(i, j).0);
            // Either curve of an antialiased C may have a one-column gap
            // in its dark core. Only bridge a retained intermediate tone
            // connected to strong ink on both sides inside the unit box.
            // Never extend this tolerance to the erased prefix or digits.
            if source >= 110
                && (percent
                    || i <= x
                    || i + 1 >= r
                    || source >= 128
                    || target >= 145
                    || ![i - 1, i + 1].into_iter().all(|side| {
                        (j.saturating_sub(1).max(t)..=(j + 1).min(d - 1))
                            .any(|row| luma(before.get_pixel(side, row).0) < 110)
                    }))
            {
                continue;
            }
            if runs.last().is_none_or(|s| s.right < i) {
                runs.push(Stroke {
                    left: i,
                    top: j,
                    ..Default::default()
                });
            }
            let s = runs.last_mut().unwrap();
            s.right = i + 1;
            s.top = s.top.min(j);
            s.bottom = s.bottom.max(j + 1);
            s.source += 1;
            s.erased += u32::from(target >= 170);
        }
    }
    match runs.split_at_checked(text.len()) {
        Some(([zero], [sign])) if percent => {
            let ht = sign.bottom - sign.top;
            ht >= 10
                && (ht * 2 / 5..=ht * 4 / 5).contains(&(zero.right - zero.left))
                && (2..=ht / 3).contains(&(sign.left - zero.right))
                && (ht * 3 / 4..=ht * 5 / 4).contains(&(sign.right - sign.left))
                && sign.top.abs_diff(zero.top) <= ht / 5
                && sign.bottom.abs_diff(zero.bottom) <= ht / 5
                && sign.left < x
                && x - sign.left <= ht / 3
                && sign.erased >= 6
                && sign.erased * 20 >= sign.source
        }
        Some((digits, [cap, e, g, c])) if !percent => {
            let ht = cap.bottom - cap.top;
            ht >= 10
                && cap.left - digits[digits.len() - 1].right >= ht / 7
                && cap.top.abs_diff(c.top) <= ht / 5
                && cap.bottom.abs_diff(c.bottom) <= ht / 5
                && e.top >= cap.top + ht / 6
                && e.top.abs_diff(g.top) <= ht / 5
                && g.bottom >= cap.bottom + ht / 8
                && g.right <= x
                && x <= c.left + ht / 4
                && c.erased * 5 < c.source
                && [cap, e, g]
                    .iter()
                    .all(|s| s.source >= 10 && s.erased * 2 >= s.source)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_connected_preserved_curve_can_complete_the_c() {
        let size = (256, 128);
        let geometry = ImageGeometry::new(size, (0, 0, size.0, size.1), 0., size);
        let mut page = Page::new(
            0,
            "sample".into(),
            crate::model::Source::Image("unused".into()),
        );
        for (uid, kind, text, x, w) in [(1, "Value", "30", 20, 80), (2, "Unit", "Deg C", 104, 24)] {
            page.regions.push(
                serde_json::from_value(serde_json::json!({
                    "uid": uid, "kind": kind, "text": text,
                    "rect": {"x": x as f32 / 256., "y": 0.25, "w": w as f32 / 256., "h": 0.25},
                    "independently_confirmed": true, "confidence": 0.95,
                    "remove": uid == 1, "numeric_only": uid == 1
                }))
                .unwrap(),
            );
        }
        let check = |a: &RgbImage, z: &RgbImage| {
            let unit = &page.regions[1];
            lost_prefix(a, z, &page, &geometry, unit, unit.rect)
        };
        let mut src = RgbImage::from_pixel(size.0, size.1, image::Rgb([221; 3]));
        for (l, r, t, b) in [
            (22, 32, 36, 54),
            (35, 45, 36, 54),
            (51, 63, 36, 54),
            (66, 75, 41, 54),
            (78, 88, 41, 58),
            (104, 107, 38, 52),
            (108, 116, 36, 39),
            (108, 116, 51, 54),
        ] {
            for y in t..b {
                for x in l..r {
                    src.put_pixel(x, y, image::Rgb([65; 3]));
                }
            }
        }
        let mut dst = src.clone();
        for y in 32..64 {
            for x in 20..104 {
                dst.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        assert!(!check(&src, &dst), "separate marks without a bridge");
        src.put_pixel(107, 38, image::Rgb([118; 3]));
        assert!(!check(&src, &dst), "missing intermediate tone in output");
        dst.put_pixel(107, 38, image::Rgb([118; 3]));
        assert!(check(&src, &dst), "prefix erased, connected C remains");
        assert!(!check(&src, &src), "intact prefix");
    }
    #[test]
    #[ignore = "HMI_LOST_UNITS and HMI_INTACT_UNITS hold lists of archived inspection directories"]
    fn archived_unit_boundaries() -> anyhow::Result<()> {
        let mut cases = 0;
        for (key, lost) in [("HMI_LOST_UNITS", true), ("HMI_INTACT_UNITS", false)] {
            let Some(paths) = std::env::var_os(key) else {
                continue;
            };
            for path in std::env::split_paths(&paths) {
                let data: serde_json::Value =
                    serde_json::from_slice(&std::fs::read(path.join("quality.json"))?)?;
                let mut p = Page::new(
                    0,
                    "archive".into(),
                    crate::model::Source::Image(path.join("original-crop.png")),
                );
                p.regions = serde_json::from_value(data["regions"].clone())?;
                let geometry: ImageGeometry = serde_json::from_value(data["geometry"].clone())?;
                let a = image::open(path.join("comparison-original.png"))?.into_rgb8();
                let z = image::open(path.join("normalized.png"))?.into_rgb8();
                let mut hits = Vec::new();
                for unit in p
                    .regions
                    .iter()
                    .filter(|r| r.kind == Kind::Unit && !r.remove)
                {
                    if let Some(rect) = geometry.map_rect(unit.rect) {
                        if lost_prefix(&a, &z, &p, &geometry, unit, rect) {
                            hits.push(unit.uid);
                        }
                    }
                }
                assert_eq!(hits.len(), usize::from(lost), "{path:?} {hits:?}");
                cases += 1;
            }
        }
        assert!(cases > 0);
        Ok(())
    }
}

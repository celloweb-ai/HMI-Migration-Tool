//! Static identifiers and voting labels in a proved AFDS fire-zone table.
//! OCR's numeric spelling never grants erasure of these source labels.
use super::*;

fn sensor_suffix(text: &str) -> Option<&str> {
    let mut parts = text.trim().split('-');
    let prefix = parts.next()?;
    let system = parts.next()?;
    let suffix = parts.next()?;
    (["SD", "HD", "MAC"]
        .iter()
        .any(|p| prefix.eq_ignore_ascii_case(p))
        && !system.is_empty()
        && system.chars().all(|c| c.is_ascii_digit())
        && suffix.len() == 4
        && suffix.chars().all(|c| c.is_ascii_digit())
        && parts.next().is_none())
    .then_some(suffix)
}

fn vote(text: &str) -> bool {
    let bytes = text.trim().as_bytes();
    if !(4..=5).contains(&bytes.len())
        || !matches!(bytes[0], b'1'..=b'9')
        || !bytes[1..3].iter().all(|c| matches!(c, b'0' | b'o' | b'O'))
        || !matches!(bytes[3], b'1'..=b'9')
        || !bytes[3..].iter().all(u8::is_ascii_digit)
    {
        return false;
    }
    let total = bytes[3..]
        .iter()
        .fold(0_u32, |n, c| n * 10 + u32::from(c - b'0'));
    u32::from(bytes[0] - b'0') <= total
}

fn guarded(region: &Region, regions: &[Region], size: (u32, u32)) -> bool {
    if region.manual
        || matches!(
            region.review_choice,
            Some(crate::model::ReviewChoice::Keep | crate::model::ReviewChoice::Pending)
        )
    {
        return true;
    }
    let (a, b, c, d) = region.rect.to_pixel_rect(size.0, size.1);
    regions.iter().any(|other| {
        if other.uid == region.uid {
            return false;
        }
        if (other.kind == Kind::Protect || other.manual) && other.rect.iou(region.rect) > 0. {
            return true;
        }
        if other.kind != Kind::Unit {
            return false;
        }
        let (x, y, right, bottom) = other.rect.to_pixel_rect(size.0, size.1);
        let glyph = (d - b).max(bottom - y);
        let gap = if x >= c {
            x - c
        } else {
            a.saturating_sub(right)
        };
        y < d && bottom > b && gap <= glyph * 2
    })
}

fn as_label(region: &mut Region) {
    region.kind = Kind::Label;
    region.remove = false;
    region.removal_requested = false;
    region.numeric_only = false;
    region.number_bbox = None;
    region.review_choice = None;
}

pub(super) fn apply(regions: &mut [Region], rgb: &RgbImage) {
    let snapshot = regions.to_vec();
    let Some(title) = snapshot.iter().find(|r| {
        matches!(r.kind, Kind::Label | Kind::Tag)
            && !r.manual
            && r.confidence.unwrap_or(0.) >= 0.9
            && r.text
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_ascii_uppercase()
                .starts_with("AFDS FIRE ZONE TABLE")
    }) else {
        return;
    };
    let sensors: Vec<_> = snapshot
        .iter()
        .filter(|r| {
            r.kind == Kind::Tag
                && !r.manual
                && r.confidence.unwrap_or(0.) >= 0.9
                && r.rect.y > title.rect.y + title.rect.h
                && sensor_suffix(&r.text).is_some()
        })
        .collect();
    let distinct: std::collections::HashSet<_> = sensors
        .iter()
        .map(|r| r.text.to_ascii_uppercase())
        .collect();
    if distinct.len() < 3 {
        return;
    }
    let anchors: Vec<_> = snapshot
        .iter()
        .filter(|r| {
            r.kind == Kind::Tag
                && r.confidence.unwrap_or(0.) >= 0.9
                && is_digital_state_tag(&r.text)
        })
        .map(|r| r.rect)
        .collect();
    let fields: Vec<_> = snapshot
        .iter()
        .filter(|r| {
            r.kind == Kind::Status
                && r.remove
                && r.independently_confirmed
                && r.confidence.unwrap_or(0.) >= 0.9
                && r.text.trim().eq_ignore_ascii_case("NORMAL")
        })
        .filter_map(|r| digital_state_field(rgb, &r.text, r.rect, anchors.iter().copied()))
        .collect();
    let (w, h) = rgb.dimensions();
    let mut votes = Vec::new();
    for region in regions.iter_mut().filter(|r| {
        matches!(r.kind, Kind::Value | Kind::Label)
            && r.confidence.unwrap_or(0.) >= 0.9
            && r.rect.y > title.rect.y + title.rect.h
    }) {
        if guarded(region, &snapshot, (w, h)) {
            continue;
        }
        let (a, b, c, d) = region.rect.to_pixel_rect(w, h);
        let id = region.text.trim();
        let identifier = id.len() == 4
            && id.chars().all(|c| c.is_ascii_digit())
            && sensors.iter().any(|tag| {
                if sensor_suffix(&tag.text) != Some(id) {
                    return false;
                }
                let (x, y, right, bottom) = tag.rect.to_pixel_rect(w, h);
                let glyph = (d - b).max(bottom - y);
                let (cx, cy) = ((a + c) / 2, (b + d) / 2);
                cy < (y + bottom) / 2
                    && (y + bottom) / 2 - cy <= glyph * 5 / 2
                    && cx >= (x + right) / 2
                    && cx <= right + glyph * 4
            });
        let voting = vote(id)
            && fields.iter().any(|field| {
                let (_, top, right, bottom) = field.to_pixel_rect(w, h);
                let glyph = (d - b).max(bottom - top);
                a.saturating_add(glyph / 4) >= right
                    && a <= right + glyph * 5 / 2
                    && ((b + d) / 2).abs_diff((top + bottom) / 2) <= glyph * 2 / 3
            });
        if identifier || voting {
            if voting {
                votes.push((region.text.clone(), region.rect));
            }
            as_label(region);
        }
    }
    // A merged OCR tag cannot turn a vote into an equipment identifier. Keep
    // both separate detections and the original mixed spelling as a label.
    for region in regions
        .iter_mut()
        .filter(|r| matches!(r.kind, Kind::Tag | Kind::Label))
    {
        if guarded(region, &snapshot, (w, h)) {
            continue;
        }
        let compact = region.text.split_whitespace().collect::<String>();
        let mixed = votes.iter().any(|(text, rect)| {
            sensors.iter().any(|tag| {
                let expected = format!("{}{}", text.trim(), tag.text.trim());
                if tag.uid == region.uid
                    || !compact.eq_ignore_ascii_case(&expected)
                    || !region.rect.contains_center(*rect)
                    || !region.rect.contains_center(tag.rect)
                    || rect.x + rect.w > tag.rect.x
                {
                    return false;
                }
                let left = rect.x.min(tag.rect.x);
                let right = (rect.x + rect.w).max(tag.rect.x + tag.rect.w);
                let top = rect.y.min(tag.rect.y);
                let bottom = (rect.y + rect.h).max(tag.rect.y + tag.rect.h);
                region.rect.x >= left - (right - left) * 0.05
                    && region.rect.x + region.rect.w <= right + (right - left) * 0.05
                    && region.rect.y >= top - (bottom - top) * 0.2
                    && region.rect.y + region.rect.h <= bottom + (bottom - top) * 0.2
            })
        });
        if mixed {
            as_label(region);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(kind: Kind, text: &str, x: u32, y: u32, width: u32, height: u32) -> Region {
        let rect = BoxN {
            x: x as f32 / 1200.,
            y: y as f32 / 700.,
            w: width as f32 / 1200.,
            h: height as f32 / 700.,
        };
        Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect,
            manual: false,
            remove: matches!(kind, Kind::Value | Kind::Status),
            numeric_only: kind == Kind::Value,
            number_bbox: (kind == Kind::Value).then_some(rect),
            confidence: Some(0.99),
            independently_confirmed: kind != Kind::Tag,
            removal_requested: false,
            review_choice: None,
        }
    }

    fn fixture() -> (RgbImage, Vec<Region>) {
        let mut rgb = RgbImage::from_pixel(1200, 700, image::Rgb([192; 3]));
        for y in 220..260 {
            for x in 580..800 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        for y in 185..225 {
            for x in 1070..1200 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let regions = vec![
            region(
                Kind::Label,
                "AFDS FIRE ZONE TABLE (FZ18,FZ19)",
                50,
                20,
                650,
                36,
            ),
            region(Kind::Tag, "SD-6230-1801", 100, 190, 230, 24),
            region(Kind::Tag, "HD-6230-1806", 100, 280, 230, 24),
            region(Kind::Tag, "MAC-6230-1801", 100, 370, 230, 24),
            region(Kind::Value, "1801", 350, 155, 80, 28),
            region(Kind::Value, "1806", 350, 245, 80, 28),
            region(Kind::Value, "1801", 350, 335, 80, 28),
            region(Kind::Tag, "XA-6218-01", 610, 180, 160, 24),
            region(Kind::Status, "NORMAL", 605, 228, 160, 28),
            region(Kind::Value, "20017", 820, 226, 82, 28),
            region(Kind::Tag, "HD-6230-1905", 905, 230, 250, 24),
            region(Kind::Tag, "20017HD-6230-1905", 818, 224, 340, 32),
            region(Kind::Value, "1905", 1080, 193, 70, 28),
            region(Kind::Unit, "Bar", 1158, 193, 38, 28),
        ];
        (rgb, regions)
    }

    #[test]
    fn suffixes_and_votes_are_static_only_in_the_proved_fire_zone_table() {
        let (rgb, original) = fixture();
        let mut regions = original.clone();
        apply(&mut regions, &rgb);
        for i in [4, 5, 6, 9, 11] {
            assert_eq!(regions[i].kind, Kind::Label, "{}", regions[i].text);
            assert!(!regions[i].remove && !regions[i].numeric_only);
            assert!(regions[i].number_bbox.is_none());
            assert_eq!(regions[i].uid, original[i].uid);
            assert_eq!(regions[i].text, original[i].text);
            assert_eq!(regions[i].rect, original[i].rect);
        }
        assert_eq!(
            regions[10], original[10],
            "The separate complete tag remains inventoried"
        );
        assert_eq!(
            regions[12], original[12],
            "A real reading with a unit is not a sensor suffix"
        );
        assert_eq!(regions[13], original[13]);
        let once = regions.clone();
        apply(&mut regions, &rgb);
        assert_eq!(regions, once);
        for mode in 0..8 {
            let mut rs = original.clone();
            match mode {
                0 => rs[0].text = "AFDS OVERVIEW".into(),
                1 => {
                    rs[2].text = "PI-6230-1806".into();
                    rs[3].text = "PI-6230-1801".into();
                }
                2 => rs[4].text = "1802".into(),
                3 => rs[4].rect.x = 0.9,
                4 => rs[4].choose(crate::model::ReviewChoice::Keep),
                5 => rs.push(region(Kind::Protect, "keep", 350, 155, 80, 28)),
                6 => rs.push(region(Kind::Unit, "Bar", 435, 155, 45, 28)),
                _ => rs[4].manual = true,
            }
            let target = rs[4].clone();
            apply(&mut rs, &rgb);
            assert_eq!(rs[4], target, "ID negative {mode}");
        }
        for mode in 0..7 {
            let mut rs = original.clone();
            let mut source = rgb.clone();
            match mode {
                0 => rs[9].text = "3002".into(),
                1 => rs[9].rect.y = 0.8,
                2 => rs[8].independently_confirmed = false,
                3 => rs[7].text = "PI-6218-01".into(),
                4 => {
                    for y in 220..260 {
                        for x in 580..800 {
                            source.put_pixel(x, y, image::Rgb([192; 3]));
                        }
                    }
                }
                5 => rs[9].choose(crate::model::ReviewChoice::Keep),
                _ => rs[9].manual = true,
            }
            let target = rs[9].clone();
            apply(&mut rs, &source);
            assert_eq!(rs[9], target, "Voting negative {mode}");
            assert_eq!(
                rs[11].kind,
                Kind::Tag,
                "No mixed-tag change without a proved vote"
            );
        }
        let mut rs = original.clone();
        rs[10].text = "HD-6230-1906".into();
        apply(&mut rs, &rgb);
        assert_eq!(
            rs[11].kind,
            Kind::Tag,
            "The mixed tag requires the exact separate suffix"
        );
        for text in [
            "1001", "1004", "1005", "2002", "2005", "20010", "20014", "20017", "2oo17",
        ] {
            assert!(vote(text), "{text}");
        }
        for text in [
            "1801", "1905", "3002", "0002", "2000", "200170", "2.17", "2oo",
        ] {
            assert!(!vote(text), "{text}");
        }
    }

    #[test]
    fn static_ids_votes_and_table_pixels_survive_while_normal_and_real_reading_clear() {
        let (mut source, mut regions) = fixture();
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        for r in regions.iter().filter(|r| !r.text.starts_with("20017HD")) {
            let (x, y, _, _) = r.rect.to_pixel_rect(1200, 700);
            imageproc::drawing::draw_text_mut(
                &mut source,
                image::Rgb([40; 3]),
                x as i32,
                y as i32,
                22.,
                &font,
                &r.text,
            );
        }
        for y in 120..600 {
            for x in [80, 500, 805, 1170] {
                source.put_pixel(x, y, image::Rgb([64; 3]));
            }
        }
        for x in 80..1171 {
            for y in [120, 600] {
                source.put_pixel(x, y, image::Rgb([64; 3]));
            }
        }
        let original_regions = regions.clone();
        apply(&mut regions, &source);
        let mut page = Page::new(
            0,
            "fire zone table".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions = regions;
        let settings = crate::model::Settings {
            trim_system_chrome: false,
            deskew: false,
            ..Default::default()
        };
        let output =
            crate::processing::clean(&DynamicImage::ImageRgb8(source.clone()), &page, &settings);
        for i in [4, 5, 6, 9] {
            let (a, b, c, d) = original_regions[i].rect.to_pixel_rect(1200, 700);
            let mut ink = 0;
            for y in b..d {
                for x in a..c {
                    ink += usize::from(source.get_pixel(x, y)[0] < 145);
                    assert_eq!(
                        output.get_pixel(x, y),
                        source.get_pixel(x, y),
                        "Static label {} at {x},{y}",
                        original_regions[i].text
                    );
                }
            }
            assert!(ink > 10);
        }
        for i in [8, 12] {
            let (a, b, c, d) = original_regions[i].rect.to_pixel_rect(1200, 700);
            let ink = (b..d)
                .flat_map(|y| (a..c).map(move |x| (x, y)))
                .filter(|&(x, y)| output.get_pixel(x, y)[0] < 145)
                .count();
            assert_eq!(ink, 0, "Remove only dynamic {}", original_regions[i].text);
        }
        let (a, b, c, d) = original_regions[13].rect.to_pixel_rect(1200, 700);
        for y in b..d {
            for x in a..c {
                assert_eq!(output.get_pixel(x, y), source.get_pixel(x, y), "Bar unit");
            }
        }
        for y in 120..600 {
            for x in [80, 500, 805, 1170] {
                assert_eq!(
                    output.get_pixel(x, y),
                    source.get_pixel(x, y),
                    "Table spine"
                );
            }
        }
        for x in 80..1171 {
            for y in [120, 600] {
                assert_eq!(output.get_pixel(x, y), source.get_pixel(x, y), "Table rim");
            }
        }
    }
}

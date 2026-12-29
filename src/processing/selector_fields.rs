//! Values displayed by known selector widgets are variable content. Their
//! equipment references remain in the original OCR inventory; only rendering
//! assigns them a dynamic role inside a proven bright field.
use super::*;

#[derive(Default)]
pub(super) struct Plan {
    fields: Vec<(BoxN, [u8; 3])>,
}

impl Plan {
    pub(super) fn capture(source: &RgbImage, page: &Page) -> Self {
        let headings: Vec<_> = page
            .regions
            .iter()
            .filter_map(|r| {
                let text = r.text.trim().to_ascii_uppercase();
                (r.confidence.unwrap_or(0.) >= 0.85
                    && matches!(
                        text.as_str(),
                        "TRIP MULTIPLIER"
                            | "STANDBY SELECTOR"
                            | "SELECTOR"
                            | "TANK FILLING SELECTOR"
                            | "FW TANK FILLING SELECTOR"
                    ))
                .then(|| r.rect.clipped_local(page.crop).map(|rect| (text, rect)))
                .flatten()
            })
            .collect();
        if headings.is_empty() {
            return Self::default();
        }
        let (w, h) = source.dimensions();
        let mut fields = Vec::new();
        for (a, b, c, d) in crate::ocr::detect_indicator_pill_boxes(source) {
            if (c - a) * (d - b) > 65_536 || d - b <= 4 {
                continue;
            }
            let field = BoxN {
                // The bright-component detector samples every second source
                // pixel. Its outermost cell can contain a one-pixel rim.
                x: (a + 2) as f32 / w as f32,
                y: (b + 2) as f32 / h as f32,
                w: (c - a - 4) as f32 / w as f32,
                h: (d - b - 4) as f32 / h as f32,
            };
            if page.regions.iter().any(|r| {
                (r.kind == Kind::Unit
                    || r.kind == Kind::Protect
                    || crate::safety::is_safety(r)
                    || r.manual && !r.remove)
                    && r.rect
                        .clipped_local(page.crop)
                        .is_some_and(|r| r.iou(field) > 0.)
            }) {
                continue;
            }
            let matched = headings.iter().any(|(name, heading)| {
                let cx = field.x + field.w * 0.5;
                if field.y < heading.y + heading.h
                    || field.y - heading.y > heading.h * 15.
                    || (cx - heading.x - heading.w * 0.5).abs() > heading.w * 1.6
                {
                    return false;
                }
                if name == "SELECTOR" {
                    let tank = page.regions.iter().any(|r| {
                        r.kind == Kind::Label
                            && !r.manual
                            && r.confidence.unwrap_or_default() >= 0.9
                            && r.text.trim().to_ascii_uppercase().ends_with("TANK FILLING")
                            && r.rect.clipped_local(page.crop).is_some_and(|line| {
                                line.y < heading.y
                                    && heading.y - line.y < 2. * heading.h
                                    && (line.x + 0.5 * line.w - heading.x - 0.5 * heading.w).abs()
                                        <= 0.25 * heading.w
                            })
                    });
                    if !tank {
                        return false;
                    }
                }
                if name.ends_with("SELECTOR") {
                    field.y - heading.y <= heading.h * 7.
                        && field.w <= heading.w * 1.9
                        && page.regions.iter().any(|r| {
                            r.kind == Kind::Tag
                                && r.text.trim().to_ascii_uppercase().starts_with("HS-")
                                && r.rect.clipped_local(page.crop).is_some_and(|tag| {
                                    tag.y > heading.y
                                        && tag.y < field.y
                                        && (tag.x + tag.w * 0.5 - cx).abs() <= field.w
                                })
                        })
                } else {
                    page.regions.iter().any(|r| {
                        let up = r.text.trim().to_ascii_uppercase().replace(' ', "_");
                        if !matches!(up.as_str(), "RESET" | "MUL_GRP_SEL" | "MUL_ENABLE") {
                            return false;
                        }
                        let Some(caption) = r.rect.clipped_local(page.crop) else {
                            return false;
                        };
                        caption.y > heading.y
                            && caption.y < field.y
                            && field.y - caption.y <= caption.h.max(field.h) * 2.
                            && (caption.x + caption.w * 0.5 - cx).abs() <= field.w * 0.6
                            && page.regions.iter().any(|peer| {
                                peer.uid != r.uid
                                    && peer.text.trim().replace(' ', "_").eq_ignore_ascii_case(&up)
                                    && peer
                                        .rect
                                        .clipped_local(page.crop)
                                        .is_some_and(|p| (p.y - caption.y).abs() <= caption.h)
                            })
                    })
                }
            });
            if !matched {
                continue;
            }
            let samples: Vec<_> = (b..d)
                .flat_map(|y| [a, c - 1].map(move |x| (x, y)))
                .map(|(x, y)| source.get_pixel(x as u32, y as u32).0)
                .filter(|p| px_sat(*p) <= 14 && luma(*p) >= 206)
                .collect();
            if samples.len() < 8 {
                continue;
            }
            fields.push((field, median_rgb_of(&samples, [221; 3])));
            if fields.len() == 48 {
                break;
            }
        }
        Self { fields }
    }

    pub(super) fn assign_render_roles(&self, page: &mut Page) {
        for r in &mut page.regions {
            if !r.manual
                && !matches!(
                    r.kind,
                    Kind::Unit | Kind::Protect | Kind::Interlock | Kind::Alarm
                )
                && !crate::safety::is_safety(r)
                && r.rect.clipped_local(page.crop).is_some_and(|r| {
                    self.fields.iter().any(|(f, _)| {
                        f.contains_center(r)
                            && r.x >= f.x - f.w * 0.02
                            && r.x + r.w <= f.x + f.w * 1.02
                            && r.y >= f.y - f.h * 0.1
                            && r.y + r.h <= f.y + f.h * 1.1
                    })
                })
            {
                r.kind = Kind::Status;
                r.remove = true;
                r.removal_requested = true;
                r.review_choice = Some(crate::model::ReviewChoice::Remove);
                r.numeric_only = false;
                r.number_bbox = None;
            }
        }
    }

    pub(super) fn erase(&self, image: &mut RgbImage, protected: &[(u32, u32)]) {
        for (rect, background) in &self.fields {
            let (a, b, c, d) = rect.to_pixel_rect(image.width(), image.height());
            for y in b..d {
                for x in a..c {
                    if protected.binary_search(&(x, y)).is_err() {
                        image.put_pixel(x, y, Rgb(*background));
                    }
                }
            }
        }
    }

    pub(super) fn protect(&self, mask: &mut image::GrayImage) {
        for (rect, _) in &self.fields {
            let (a, b, c, d) = rect.to_pixel_rect(mask.width(), mask.height());
            for y in b..d {
                for x in a..c {
                    mask.put_pixel(x, y, image::Luma([255]));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn standby_selection_is_render_only_and_requires_widget_context_and_a_real_field() {
        use imageproc::drawing::draw_text_mut;
        let mut source = RgbImage::from_pixel(800, 500, Rgb([192; 3]));
        for y in 200..248 {
            for x in 220..540 {
                source.put_pixel(
                    x,
                    y,
                    Rgb([if y == 200 || y == 247 || x == 220 || x == 539 {
                        150
                    } else {
                        221
                    }; 3]),
                );
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        draw_text_mut(&mut source, Rgb([40; 3]), 280, 207, 28., &font, "PBE-1001C");
        let region =
            |text: &str, kind, x: f32, y: f32, width: f32, height: f32| crate::model::Region {
                uid: crate::model::new_region_id(),
                text: text.into(),
                kind,
                rect: BoxN {
                    x: x / 800.,
                    y: y / 500.,
                    w: width / 800.,
                    h: height / 500.,
                },
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: true,
                removal_requested: false,
                review_choice: None,
            };
        let mut page = Page::new(
            0,
            "selector".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions = vec![
            region("STANDBY SELECTOR", Kind::Label, 220., 100., 320., 25.),
            region("HS-1001-01", Kind::Tag, 300., 160., 160., 22.),
            region("PBE-1001C", Kind::Tag, 280., 207., 170., 30.),
        ];
        let plan = Plan::capture(&source, &page);
        assert_eq!(plan.fields.len(), 1);
        let mut render_page = page.clone();
        plan.assign_render_roles(&mut render_page);
        assert_eq!(page.regions[2].kind, Kind::Tag, "inventory is unchanged");
        assert_eq!(render_page.regions[2].kind, Kind::Status);
        let mut cleaned = source.clone();
        plan.erase(&mut cleaned, &[]);
        assert_eq!(cleaned.get_pixel(300, 222).0, [221; 3]);
        for (x, y, p) in source.enumerate_pixels() {
            if x == 220 || x == 539 || y == 200 || y == 247 {
                assert_eq!(cleaned.get_pixel(x, y), p);
            }
        }
        page.regions[1].text = "PI-1001".into();
        assert!(Plan::capture(&source, &page).fields.is_empty());
        page.regions[1].text = "HS-1001-01".into();
        page.regions
            .push(region("mm", Kind::Unit, 300., 207., 20., 30.));
        assert!(Plan::capture(&source, &page).fields.is_empty());
    }
}

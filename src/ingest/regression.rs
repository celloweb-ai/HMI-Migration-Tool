use super::*;

#[test]
fn raster_admission_and_decoder_share_axis_limits() {
    let path = std::env::temp_dir().join(format!("hmi-wide-raster-{}.bmp", std::process::id()));
    image::RgbImage::new(16001, 2).save(&path).unwrap();
    assert!(import(&path, 0).is_err());
    assert!(load_native(&Source::Image(path.clone())).is_err());
    std::fs::remove_file(path).unwrap();
}

fn pdf_fixture(angle: i32, cropped: bool) -> Vec<u8> {
    let content = b"BT /F1 24 Tf 100 100 Td (12345) Tj ET";
    let crop = if cropped {
        "/CropBox [50 50 550 350]"
    } else {
        ""
    };
    let objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 400] {crop} /Rotate {angle} /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>").into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        [format!("<< /Length {} >>\nstream\n",content.len()).into_bytes(),content.to_vec(),b"\nendstream".to_vec()].concat(),
    ];
    let mut data = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![0];
    for (index, object) in objects.iter().enumerate() {
        offsets.push(data.len());
        data.extend(format!("{} 0 obj\n", index + 1).as_bytes());
        data.extend(object);
        data.extend(b"\nendobj\n");
    }
    let xref = data.len();
    data.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for offset in offsets.iter().skip(1) {
        data.extend(format!("{offset:010} 00000 n \n").as_bytes());
    }
    data.extend(
        format!(
            "trailer << /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    data
}

#[test]
fn native_pdf_tokens_match_pixels_for_page_rotations_and_crop_boxes() {
    for angle in [0, 90, 180, 270] {
        for cropped in [false, true] {
            let path = std::env::temp_dir().join(format!(
                "hmi-pdf-geometry-{}-{angle}-{cropped}.pdf",
                std::process::id()
            ));
            std::fs::write(&path, pdf_fixture(angle, cropped)).unwrap();
            let src = Source::Pdf {
                path: path.clone(),
                page: 0,
            };
            let img = load(&src, 600).unwrap().to_rgb8();
            let tokens = extract_pdf_text_tokens(&src, BoxN::default()).unwrap();
            assert_eq!(tokens.len(), 1);
            assert_eq!(tokens[0].text, "12345");
            let (mut x0, mut y0, mut x1, mut y1) = (img.width(), img.height(), 0, 0);
            for (x, y, p) in img.enumerate_pixels() {
                if p.0.iter().all(|c| *c < 100) {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x + 1);
                    y1 = y1.max(y + 1);
                }
            }
            let ink = BoxN {
                x: x0 as f32 / img.width() as f32,
                y: y0 as f32 / img.height() as f32,
                w: (x1 - x0) as f32 / img.width() as f32,
                h: (y1 - y0) as f32 / img.height() as f32,
            };
            assert!(
                tokens[0].rect.iou(ink) > 0.75,
                "rotation {angle}, crop {cropped}: {:?} vs {ink:?}",
                tokens[0].rect
            );
            let partial = BoxN {
                x: (ink.x - 0.02).max(0.),
                y: (ink.y - 0.02).max(0.),
                w: (ink.w + 0.04).min(1. - ink.x),
                h: (ink.h + 0.04).min(1. - ink.y),
            };
            let local = extract_pdf_text_tokens(&src, partial).unwrap();
            assert!(local[0].rect.global(partial).iou(tokens[0].rect) > 0.95);
            release_thread_documents();
            std::fs::remove_file(path).unwrap();
        }
    }
}

fn image_pdf_fixture(angle: i32, cropped: bool) -> Vec<u8> {
    composite_pdf_fixture(angle, cropped, "")
}

fn composite_pdf_fixture(angle: i32, cropped: bool, extra: &str) -> Vec<u8> {
    pdf_figure_fixture(angle, cropped, "240 0 0 160 170 110", extra)
}

fn pdf_figure_fixture(angle: i32, cropped: bool, matrix: &str, extra: &str) -> Vec<u8> {
    let crop = if cropped {
        "/CropBox [50 50 550 350]"
    } else {
        ""
    };
    let operators = format!("q {matrix} cm /Im0 Do Q {extra}");
    let content = operators.as_bytes();
    let objects=[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 600 400] {crop} /Rotate {angle} /Resources << /XObject << /Im0 4 0 R >> >> /Contents 5 0 R >>").into_bytes(),
        [b"<< /Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length 3 >>\nstream\n".as_slice(),&[0,0,0],b"\nendstream"].concat(),
        [format!("<< /Length {} >>\nstream\n",content.len()).as_bytes(),content,b"\nendstream"].concat(),
    ];
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![];
    for (i, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend(object);
        out.extend(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for offset in offsets {
        out.extend(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend(
        format!(
            "trailer << /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}

#[test]
fn image_object_crop_matches_rendered_bounds_for_rotations_and_offset_cropboxes() {
    for angle in [0, 90, 180, 270] {
        for cropped in [false, true] {
            let path = std::env::temp_dir().join(format!(
                "hmi-image-crop-{}-{angle}-{cropped}.pdf",
                std::process::id()
            ));
            std::fs::write(&path, image_pdf_fixture(angle, cropped)).unwrap();
            let source = Source::Pdf {
                path: path.clone(),
                page: 0,
            };
            let rgb = load(&source, 600).unwrap().to_rgb8();
            let (mut left, mut top, mut right, mut bottom) = (rgb.width(), rgb.height(), 0, 0);
            for (x, y, p) in rgb.enumerate_pixels() {
                if p.0.iter().all(|v| *v < 80) {
                    left = left.min(x);
                    top = top.min(y);
                    right = right.max(x + 1);
                    bottom = bottom.max(y + 1);
                }
            }
            let expected = BoxN {
                x: left as f32 / rgb.width() as f32,
                y: top as f32 / rgb.height() as f32,
                w: (right - left) as f32 / rgb.width() as f32,
                h: (bottom - top) as f32 / rgb.height() as f32,
            };
            let actual = largest_pdf_image_crop(&source).unwrap().unwrap();
            assert!(
                actual.iou(expected) > 0.97,
                "angle={angle} crop={cropped}: {actual:?} vs {expected:?}"
            );
            std::fs::remove_file(path).unwrap();
        }
    }
    let path = std::env::temp_dir().join(format!(
        "hmi-image-crop-fallback-{}.pdf",
        std::process::id()
    ));
    std::fs::write(&path, pdf_fixture(90, true)).unwrap();
    assert!(largest_pdf_image_crop(&Source::Pdf {
        path: path.clone(),
        page: 0
    })
    .unwrap()
    .is_none());
    std::fs::remove_file(path).unwrap();
}

fn occurrence_docx(path: &Path, valid: bool, mixed: bool) {
    use std::io::Write;
    let mut png = Cursor::new(Vec::new());
    image::RgbImage::from_fn(3, 2, |x, _| image::Rgb([x as u8 * 80, 10, 20]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let file = std::fs::File::create(path).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("word/_rels/document.xml.rels", options)
        .unwrap();
    zip.write_all(br#"<Relationships><Relationship Id="a" Target="media/a.png"/><Relationship Id="b" Target="media/b.png"/></Relationships>"#).unwrap();
    zip.start_file("word/document.xml", options).unwrap();
    zip.write_all(br#"<document><body><p><r><t>UNIQUE_ALPHA</t></r><pic><blip embed="a"/></pic></p><p/><p><r><t>UNIQUE_BETA</t></r><pic><blip embed="a"/><xfrm flipH="1"/></pic></p><p><r><t>UNIQUE_GAMMA</t></r><pic><blip embed="b"/></pic></p></body></document>"#).unwrap();
    zip.start_file("word/media/a.png", options).unwrap();
    zip.write_all(if valid {
        png.get_ref().as_slice()
    } else {
        b"not an image"
    })
    .unwrap();
    zip.start_file("word/media/b.png", options).unwrap();
    zip.write_all(if valid && !mixed {
        png.get_ref().as_slice()
    } else {
        b"not an image"
    })
    .unwrap();
    zip.finish().unwrap();
}

#[test]
fn docx_search_keeps_occurrence_identity_transform_order_and_legacy_sources() {
    use std::sync::{atomic::AtomicBool, Arc};
    let path = std::env::temp_dir().join(format!("hmi-occurrence-{}.docx", std::process::id()));
    occurrence_docx(&path, true, false);
    let pages = import(&path, 0).unwrap();
    assert_eq!(pages.len(), 3);
    assert_eq!(
        pages.iter().map(|p| p.id).collect::<Vec<_>>(),
        vec![0, 1, 2]
    );
    assert_eq!(
        load_native(&pages[0].source)
            .unwrap()
            .to_rgb8()
            .get_pixel(0, 0)
            .0,
        [0, 10, 20]
    );
    assert_eq!(
        load_native(&pages[1].source)
            .unwrap()
            .to_rgb8()
            .get_pixel(0, 0)
            .0,
        [160, 10, 20]
    );
    let texts = extract_docx_figure_texts(&path).unwrap();
    assert_eq!(
        texts.get(&("word/media/a.png".into(), 0)).unwrap(),
        "UNIQUE_ALPHA"
    );
    assert_eq!(
        texts.get(&("word/media/a.png".into(), 1)).unwrap(),
        "UNIQUE_BETA"
    );
    let (sender, receiver) = crate::worker::start(
        eframe::egui::Context::default(),
        Arc::new(AtomicBool::new(false)),
    );
    for (query, wanted) in [("UNIQUE_ALPHA", 0), ("UNIQUE_BETA", 1), ("UNIQUE_GAMMA", 2)] {
        sender
            .send((
                1,
                crate::worker::Task::SearchText(pages.clone(), query.into(), 1),
            ))
            .unwrap();
        let (_, message) = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        let crate::worker::Message::SearchResults(_, found, _) = message else {
            panic!("Unexpected search result");
        };
        assert_eq!(found, vec![wanted]);
    }
    drop(sender);
    let mut legacy = serde_json::to_value(&pages[1].source).unwrap();
    legacy["Docx"].as_object_mut().unwrap().remove("occurrence");
    let old: Source = serde_json::from_value(legacy).unwrap();
    assert_eq!(
        load_native(&old).unwrap().to_rgb8().get_pixel(0, 0).0,
        [160, 10, 20]
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn docx_import_rejects_all_undecodable_media_and_reports_partial_admission() {
    let path = std::env::temp_dir().join(format!("hmi-docx-admission-{}.docx", std::process::id()));
    occurrence_docx(&path, false, false);
    assert!(import(&path, 0).is_err());
    occurrence_docx(&path, true, true);
    let pages = import(&path, 0).unwrap();
    assert_eq!(pages.len(), 2);
    assert!(pages
        .iter()
        .all(|p| p.warnings.iter().any(|w| w.contains("descartada"))));
    assert!(pages.iter().all(|p| load_native(&p.source).is_ok()));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn alpha_uses_opaque_edges_for_light_and_dark_sources() {
    for bg in [20, 225] {
        let mut source = image::RgbaImage::from_pixel(7, 7, image::Rgba([bg, bg, bg, 255]));
        source.put_pixel(3, 3, image::Rgba([200, 0, 80, 0]));
        let source = DynamicImage::ImageRgba8(source);
        let color = alpha_background(&source);
        assert_eq!(color, [bg; 3]);
        assert_eq!(opaque(&source, color).get_pixel(3, 3).0, color);
        assert!(alpha_warning(&source).unwrap().contains(&bg.to_string()));
    }
}

#[test]
fn contextual_docx_text_keeps_xml_entities_tabs_breaks_and_cdata() {
    let xml = br#"<document><p><t>A&amp;B</t><tab/><t><![CDATA[<01>]]></t><br/><t>C&#x44;</t></p></document>"#;
    let targets = HashMap::new();
    let parsed = parse_docx_paragraphs(xml, &targets).unwrap();
    assert_eq!(parsed[0].text.trim(), "A&B\t<01>\nCD");
}

#[test]
fn multiple_pdf_images_or_vector_overlay_require_explicit_crop() {
    for (n, extra) in ["q 120 0 0 100 10 10 cm /Im0 Do Q", "10 10 40 40 re f"]
        .iter()
        .enumerate()
    {
        let path =
            std::env::temp_dir().join(format!("review-overlay-{}-{n}.pdf", std::process::id()));
        std::fs::write(&path, composite_pdf_fixture(0, false, extra)).unwrap();
        let source = Source::Pdf {
            path: path.clone(),
            page: 0,
        };
        let frame = load(&source, 600).unwrap();
        assert_eq!(
            largest_pdf_image_crop(&source).unwrap(),
            Some(BoxN::default())
        );
        assert_eq!(
            crate::worker::compute_auto_crop(&source, &frame),
            BoxN::default()
        );
        release_thread_documents();
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn figure_suggestion_is_opt_in_and_rejects_overlap_or_two_screens() {
    for (i, (extra, expected)) in [
        ("q 40 0 0 15 10 10 cm /Im0 Do Q 12 70 34 20 re f", true),
        ("q 40 0 0 15 210 210 cm /Im0 Do Q", false),
        ("q 150 0 0 140 5 5 cm /Im0 Do Q", false),
    ]
    .into_iter()
    .enumerate()
    {
        let path = std::env::temp_dir().join(format!("hmi-figure-{}-{i}.pdf", std::process::id()));
        let pdf = pdf_figure_fixture(0, false, "400 0 0 240 170 110", extra);
        std::fs::write(&path, pdf).unwrap();
        let source = Source::Pdf {
            path: path.clone(),
            page: 0,
        };
        assert_eq!(
            largest_pdf_image_crop(&source).unwrap(),
            Some(BoxN::default())
        );
        assert_eq!(
            suggest_pdf_figure_crop(&source).unwrap().is_some(),
            expected
        );
        let details = pdf_render_details(&source, (1200, 800)).unwrap().unwrap();
        assert_eq!(details["limited"], true);
        assert_eq!(details["images"], 2);
        assert_eq!(details["effective_dpi"][0], 144.);
        release_thread_documents();
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn pdfium_resolution_never_searches_relative_paths_or_a_release_build_tree() {
    let exe = std::env::current_exe().unwrap();
    let dir = exe.parent().unwrap();
    let choices: Vec<_> = pdfium_candidates(dir).collect();
    assert_eq!(choices[0], dir.join("pdfium.dll"));
    assert_eq!(choices.len(), 1 + usize::from(cfg!(debug_assertions)));
    assert!(pdfium_candidates(Path::new("relative")).all(|p| p.is_absolute()));
}

#[test]
fn zero_dimension_alpha_edges_are_empty_even_when_only_one_axis_is_zero() {
    for (width, height) in [(0, 0), (0, 1), (1, 0)] {
        let image = DynamicImage::new_rgba8(width, height);
        assert_eq!(alpha_background(&image), [255; 3]);
    }
}

#[test]
fn signed_pdfium_page_counts_are_checked_before_session_conversion() {
    let max = crate::session::MAX_PAGES as i32;
    for count in [i32::MIN, -1, 0, max + 1, 65_537, i32::MAX] {
        assert!(pdf_page_count(count).is_err(), "count = {count}");
    }
    assert_eq!(pdf_page_count(1).unwrap(), 1);
    assert_eq!(i32::from(pdf_page_count(max).unwrap()), max);
}

#[test]
fn pdf_search_rejects_excess_pages_characters_and_utf8_bytes() {
    assert!(
        collect_pdf_texts((crate::session::MAX_PAGES + 1) as u16, 4, |_| {
            panic!("Page limit must be checked before PDFium extracts text")
        })
        .is_err()
    );
    assert!(check_pdf_chars(-1).is_err());
    assert!(check_pdf_chars(MAX_PDF_PAGE_CHARS).is_ok());
    assert!(check_pdf_chars(MAX_PDF_PAGE_CHARS + 1).is_err());
    assert!(collect_pdf_texts(2, 4, |_| Ok("á".into())).is_ok());
    assert!(collect_pdf_texts(3, 4, |_| Ok("á".into())).is_err());
}

#[test]
fn pdf_object_budget_is_shared_across_visits() {
    let path = crate::preferences::unique_temp_path(&std::env::temp_dir().join("scan.pdf"));
    std::fs::write(&path, pdf_fixture(0, false)).unwrap();
    with_document(&path, |document| {
        let page = document.pages().get(0)?;
        let objects = page.objects();
        let object = objects.iter().next().context("missing fixture text")?;
        let mut layout = PdfLayout::default();
        let mut remaining = 1usize;
        let identity = [1., 0., 0., 1., 0., 0.];
        scan_image_objects(&object, &page, 0, identity, &mut layout, &mut remaining)?;
        assert!(
            scan_image_objects(&object, &page, 1, identity, &mut layout, &mut remaining).is_err()
        );
        Ok(())
    })
    .unwrap();
    release_thread_documents();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn docx_layout_and_search_check_depth_and_truncation() {
    let targets = HashMap::new();
    for n in [MAX_XML_DEPTH, MAX_XML_DEPTH + 1] {
        let xml = "<p>".repeat(n) + &"</p>".repeat(n);
        assert_eq!(
            docx::figures(xml.as_bytes(), &targets).is_ok(),
            n == MAX_XML_DEPTH
        );
        assert_eq!(
            parse_docx_paragraphs(xml.as_bytes(), &targets).is_ok(),
            n == MAX_XML_DEPTH
        );
    }
    assert!(parse_docx_paragraphs(b"<document><p></p>", &targets).is_err());
}

#[test]
fn docx_search_shares_blip_targets_and_rejects_logical_amplification() {
    let targets = HashMap::from([("x".to_owned(), "a".repeat(32 * 1024))]);
    let block = r#"<blip embed="x"/><blip embed="x"></blip>"#;
    let xml = format!("<p>{block}</p>");
    let parsed = parse_docx_paragraphs(xml.as_bytes(), &targets).unwrap();
    assert_eq!(parsed[0].media.len(), 2);
    assert!(std::ptr::eq(parsed[0].media[0], parsed[0].media[1]));
    let xml = format!("<p>{}</p>", block.repeat(256));
    assert!(parse_docx_paragraphs(xml.as_bytes(), &targets).is_err());
}

#[test]
fn page_identity_is_not_the_session_page_count_and_overflow_is_transactional() {
    let path = crate::preferences::unique_temp_path(&std::env::temp_dir().join("high-id.docx"))
        .with_extension("docx");
    occurrence_docx(&path, true, false);
    let pages = import(&path, crate::session::MAX_PAGES + 27).unwrap();
    assert!(!pages.is_empty());
    assert_eq!(pages[0].id, crate::session::MAX_PAGES + 27);
    assert!(pages.iter().all(|p| p
        .warnings
        .iter()
        .any(|w| w.starts_with(DOCX_WARNING_PREFIX) && w.contains("composição"))));
    assert!(import(&path, usize::MAX).is_err());
    std::fs::remove_file(path).unwrap();
}

fn docx_members(path: &Path, members: &[(&str, &[u8])]) {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in members {
        zip.start_file(*name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn docx_structure_errors_never_fall_back_to_untransformed_raw_media() {
    let path = std::env::temp_dir().join(format!("hmi-docx-structure-{}.docx", std::process::id()));
    let rels = br#"<Relationships><Relationship Id="a" Target="media/a.png"/></Relationships>"#;
    let xml = br#"<document><p><pic><blip embed="a"/><xfrm flipH="1"/></pic></p></document>"#;
    let mut png = Cursor::new(Vec::new());
    image::RgbImage::from_fn(3, 2, |x, _| image::Rgb([x as u8 * 70, 20, 30]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    docx_members(
        &path,
        &[
            ("word/_rels/document.xml.rels", rels),
            ("word/document.xml", xml),
            ("word/media/a.png", png.get_ref()),
        ],
    );
    let pages = import(&path, 0).unwrap();
    assert_eq!(
        load_native(&pages[0].source)
            .unwrap()
            .to_rgb8()
            .get_pixel(0, 0)
            .0,
        [140, 20, 30]
    );
    // Corrupt XML bytes while retaining the ZIP member's original CRC.
    let mut bytes = std::fs::read(&path).unwrap();
    let position = bytes
        .windows(xml.len())
        .position(|part| part == xml)
        .unwrap();
    let flip = xml
        .windows(b"flipH=\"1\"".len())
        .position(|part| part == b"flipH=\"1\"")
        .unwrap();
    bytes[position + flip + 7] = b'0';
    parse_docx_paragraphs(&bytes[position..position + xml.len()], &HashMap::new()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    let error = format!("{:#}", import(&path, 0).unwrap_err()).to_lowercase();
    assert!(
        error.contains("checksum") || error.contains("crc"),
        "{error}"
    );
    docx_members(
        &path,
        &[
            ("word/_rels/document.xml.rels", rels),
            ("word/media/a.png", png.get_ref()),
        ],
    );
    assert!(import(&path, 0).is_err());
    docx_members(
        &path,
        &[
            ("word/document.xml", xml),
            ("word/media/a.png", png.get_ref()),
        ],
    );
    assert!(import(&path, 0).is_err());
    docx_members(
        &path,
        &[
            ("word/_rels/document.xml.rels", rels),
            ("word/document.xml", b"<document><p>"),
            ("word/media/a.png", png.get_ref()),
        ],
    );
    assert!(import(&path, 0).is_err());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn docx_mixed_unsupported_vml_and_unresolved_figures_are_counted_in_order() {
    let path = std::env::temp_dir().join(format!("hmi-docx-mixed-{}.docx", std::process::id()));
    let rels = br#"<Relationships><Relationship Id="v" Target="media/vector.emf"/><Relationship Id="a" Target="media/a.png"/></Relationships>"#;
    let xml = br#"<document><p><pic><blip embed="v"/></pic><imagedata id="a"/><pic><blip embed="missing"/></pic><pic><blip embed="a"/></pic></p></document>"#;
    let mut png = Cursor::new(Vec::new());
    image::RgbImage::new(3, 2)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    docx_members(
        &path,
        &[
            ("word/_rels/document.xml.rels", rels),
            ("word/document.xml", xml),
            ("word/media/a.png", png.get_ref()),
            ("word/media/vector.emf", b"unsupported"),
        ],
    );
    let pages = import(&path, 5).unwrap();
    assert_eq!(pages.len(), 1);
    assert!(matches!(
        pages[0].source,
        Source::Docx {
            occurrence: Some(3),
            ..
        }
    ));
    let warning = pages[0].warnings.join(" ");
    assert!(warning.contains("3 figura(s)"));
    for ordinal in [1, 2, 3] {
        assert!(warning.contains(&format!("Figura {ordinal}")));
    }
    assert!(warning.contains("composição completa"));
    assert!(pages[0]
        .warnings
        .iter()
        .all(|warning| warning.starts_with(DOCX_WARNING_PREFIX)));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn docx_xml_rejects_dtd_and_outside_root_content_in_all_metadata_paths() {
    for xml in [
        b"<!DOCTYPE document><document/>".as_slice(),
        b"outside<document/>",
        b"<document/>outside",
        b"<![CDATA[outside]]><document/>",
    ] {
        assert!(parse_docx_paragraphs(xml, &HashMap::new()).is_err());
        assert!(docx::figures(xml, &HashMap::new()).is_err());
    }
}

#[test]
fn synthetic_cmyk_jpeg_decodes_red_without_rgb_channel_inversion() {
    // Neutral 2x2 CMYK (0,255,255,0) fixture generated with Pillow, no plant content.
    let bytes: &[u8] = &[
        255, 216, 255, 238, 0, 14, 65, 100, 111, 98, 101, 0, 100, 0, 0, 0, 0, 0, 255, 219, 0, 67,
        0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
        1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
        1, 1, 1, 1, 1, 255, 192, 0, 20, 8, 0, 2, 0, 2, 4, 67, 17, 0, 77, 17, 0, 89, 17, 0, 75, 17,
        0, 255, 196, 0, 31, 0, 0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6,
        7, 8, 9, 10, 11, 255, 196, 0, 181, 16, 0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125, 1,
        2, 3, 0, 4, 17, 5, 18, 33, 49, 65, 6, 19, 81, 97, 7, 34, 113, 20, 50, 129, 145, 161, 8, 35,
        66, 177, 193, 21, 82, 209, 240, 36, 51, 98, 114, 130, 9, 10, 22, 23, 24, 25, 26, 37, 38,
        39, 40, 41, 42, 52, 53, 54, 55, 56, 57, 58, 67, 68, 69, 70, 71, 72, 73, 74, 83, 84, 85, 86,
        87, 88, 89, 90, 99, 100, 101, 102, 103, 104, 105, 106, 115, 116, 117, 118, 119, 120, 121,
        122, 131, 132, 133, 134, 135, 136, 137, 138, 146, 147, 148, 149, 150, 151, 152, 153, 154,
        162, 163, 164, 165, 166, 167, 168, 169, 170, 178, 179, 180, 181, 182, 183, 184, 185, 186,
        194, 195, 196, 197, 198, 199, 200, 201, 202, 210, 211, 212, 213, 214, 215, 216, 217, 218,
        225, 226, 227, 228, 229, 230, 231, 232, 233, 234, 241, 242, 243, 244, 245, 246, 247, 248,
        249, 250, 255, 218, 0, 14, 4, 67, 0, 77, 0, 89, 0, 75, 0, 0, 63, 0, 254, 254, 43, 252, 255,
        0, 235, 252, 255, 0, 235, 251, 248, 175, 255, 217,
    ];
    let image = decode(
        ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .unwrap(),
    )
    .unwrap()
    .to_rgb8();
    assert_eq!(image.dimensions(), (2, 2));
    for pixel in image.pixels() {
        assert!(
            pixel[0] >= 250 && pixel[1] <= 5 && pixel[2] <= 5,
            "{pixel:?}"
        );
    }
}

#[test]
fn embedded_invalid_icc_fails_and_alpha_has_explicit_canvas_composition() {
    use image::ImageEncoder;
    let mut bytes = Vec::new();
    let mut encoder = image::codecs::png::PngEncoder::new(&mut bytes);
    encoder.set_icc_profile(b"invalid ICC".to_vec()).unwrap();
    encoder
        .write_image(&[100, 50, 0, 128], 1, 1, image::ExtendedColorType::Rgba8)
        .unwrap();
    assert!(decode(ImageReader::with_format(
        Cursor::new(bytes),
        image::ImageFormat::Png
    ))
    .is_err());
    let image = DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        2,
        2,
        image::Rgba([100, 50, 0, 128]),
    ));
    assert_eq!(opaque(&image, [255; 3]).get_pixel(0, 0).0, [177, 152, 127]);
    assert_eq!(opaque(&image, [0; 3]).get_pixel(0, 0).0, [50, 25, 0]);
    let path = std::env::temp_dir().join(format!("hmi-alpha-canvas-{}.png", std::process::id()));
    image.save(&path).unwrap();
    assert_eq!(
        load_native(&Source::Image(path.clone()))
            .unwrap()
            .to_rgb8()
            .get_pixel(0, 0)
            .0,
        [177, 152, 127]
    );
    std::fs::remove_file(path).unwrap();
}

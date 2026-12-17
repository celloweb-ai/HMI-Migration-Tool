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

//! Deterministic visual acceptance, independent of OCR model confidence.
use super::*;
use crate::processing;
use image::{DynamicImage, Rgb, RgbImage};

pub(super) fn verify(directory: &Path) -> Result<()> {
    let mut source = RgbImage::from_pixel(1920, 1080, Rgb([192; 3]));
    for y in 100..140 {
        for x in 100..200 {
            source.put_pixel(
                x,
                y,
                Rgb(if (112..118).contains(&x) {
                    [255; 3]
                } else {
                    [205, 15, 15]
                }),
            );
        }
    }
    for y in 400..460 {
        for x in 500..600 {
            source.put_pixel(x, y, Rgb([15, 180, 190]));
        }
    }
    for y in 200..900 {
        source.put_pixel(800, y, Rgb([70; 3]));
    }
    let rectangle = |x: f32, y: f32, w: f32, h: f32| BoxN {
        x: x / 1920.,
        y: y / 1080.,
        w: w / 1920.,
        h: h / 1080.,
    };
    let region = |text: &str, kind, rect| Region {
        text: text.into(),
        kind,
        rect,
        manual: false,
        remove: false,
        numeric_only: false,
        number_bbox: None,
        confidence: Some(1.),
        independently_confirmed: true,
        uid: crate::model::new_region_id(),
        removal_requested: false,
        review_choice: None,
    };
    let mut page = Page::new(
        0,
        "Visual acceptance".into(),
        Source::Image("synthetic.png".into()),
    );
    page.regions = vec![
        region("ESD", Kind::Interlock, rectangle(100., 100., 100., 40.)),
        region(
            "Protected symbol",
            Kind::Protect,
            rectangle(500., 400., 100., 60.),
        ),
    ];
    let image = DynamicImage::ImageRgb8(source.clone());
    let styled = processing::render_final(
        &image,
        &page,
        &Settings {
            resolution: OutputResolution::FullHd1920x1080,
            trim_system_chrome: false,
            deskew: false,
            ..Settings::default()
        },
    );
    let point = |x: f32, y: f32| {
        let (x, y) = styled.geometry.map_point((x / 1920., y / 1080.));
        (
            (x * styled.image.width() as f32).floor() as u32,
            (y * styled.image.height() as f32).floor() as u32,
        )
    };
    let (bx, by) = point(150., 120.);
    let ink = styled
        .geometry
        .map_rect(rectangle(112., 110., 6., 20.))
        .context("Glyph geometry")?;
    let (a, b, c, d) = ink.to_pixel_rect(styled.image.width(), styled.image.height());
    let black = (b..d)
        .flat_map(|y| (a..c).map(move |x| (x, y)))
        .filter(|&(x, y)| styled.image.get_pixel(x, y).0 == [0; 3])
        .count();
    ensure!(
        styled.image.get_pixel(bx, by).0 == [221; 3] && black * 4 >= ((c - a) * (d - b)) as usize,
        "A placa inativa deve ter fundo cinza claro e glifo preto"
    );
    ensure!(
        styled.qa.passed,
        "QA rejeitou a placa padronizada: {:?}",
        styled.qa.reasons
    );
    // Explicit legacy protection is a pixel-fidelity contract. Default seal
    // styling is intentionally different from the active source appearance.
    page.regions[0].choose(crate::model::ReviewChoice::Keep);
    let mut original = Settings::default();
    original.apply_preset_original();
    original.resolution = OutputResolution::FullHd1920x1080;
    let untouched = processing::render_final(&image, &page, &original);
    let mut expected = processing::fit_with_report(&source, original.size(), [192; 3], &original).0;
    for p in expected.pixels_mut() {
        *p = Rgb([crate::pixel_ops::luma(p.0); 3]);
    }
    let pipe = styled
        .geometry
        .map_rect(rectangle(790., 200., 20., 700.))
        .context("Pipe geometry")?;
    let (a, b, c, d) = pipe.to_pixel_rect(styled.image.width(), styled.image.height());
    ensure!(
        (b..d)
            .flat_map(|y| (a..c).map(move |x| (x, y)))
            .all(|(x, y)| styled.image.get_pixel(x, y) == expected.get_pixel(x, y)),
        "A padronização da placa alterou a tubulação vizinha"
    );
    ensure!(
        untouched.image == expected,
        "O enquadramento em cinza alterou a geometria ou a luminância da origem"
    );
    ensure!(
        untouched.qa.passed,
        "QA não respeitou as proteções no preset Original"
    );
    untouched.image.save(directory.join("pixel-fidelity.png"))?;

    let settings = Settings {
        safety_seals: crate::safety::SealPolicy::Preserve,
        resolution: OutputResolution::FullHd1920x1080,
        trim_system_chrome: false,
        deskew: false,
        ..Settings::default()
    };
    let cleaned = processing::render_final(&image, &page, &settings);
    let geometry = &cleaned.geometry;
    for region in &page.regions {
        let area = geometry
            .map_rect(region.rect)
            .context("Protected output geometry")?;
        let (x0, y0, x1, y1) = area.to_pixel_rect(cleaned.image.width(), cleaned.image.height());
        for y in y0..y1 {
            for x in x0..x1 {
                ensure!(
                    cleaned.image.get_pixel(x, y) == expected.get_pixel(x, y),
                    "Protected pixels changed after fitting"
                );
            }
        }
    }
    for (pixel, reference) in cleaned.image.pixels().zip(expected.pixels()) {
        if reference.0 == [192; 3] {
            ensure!(pixel == reference, "Halo or noise on flat background");
        }
    }
    ensure!(cleaned.qa.passed, "QA ignorou a proteção de selo/símbolo");
    cleaned.image.save(directory.join("safety-seals.png"))?;

    page.crop = BoxN {
        x: 0.1,
        y: 0.1,
        w: 0.8,
        h: 0.8,
    };
    page.angle = 2.5;
    let rotated = processing::render_final(
        &image,
        &page,
        &Settings {
            deskew: true,
            ..settings
        },
    );
    let final_box = rotated
        .geometry
        .map_rect(page.regions[1].rect)
        .context("Box final ausente")?;
    let center_x = ((final_box.x + final_box.w / 2.) * rotated.image.width() as f32) as u32;
    let center_y = ((final_box.y + final_box.h / 2.) * rotated.image.height() as f32) as u32;
    ensure!(
        rotated.image.get_pixel(center_x, center_y).0
            == [crate::pixel_ops::luma([15, 180, 190]); 3],
        "Coordenadas finais divergiram dos pixels"
    );
    ensure!(
        rotated.qa.passed,
        "QA pós-crop/rotação não transformou as proteções"
    );
    rotated.image.save(directory.join("geometry-qa.png"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_visual_checks_preserve_pixels_seals_background_and_final_coordinates() {
        let directory = std::env::temp_dir().join(format!("hmi-visual-{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        verify(&directory).unwrap();
        std::fs::remove_dir_all(directory).unwrap();
    }
}

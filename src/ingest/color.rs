//! Convert embedded RGB/gray ICC profiles before output pixels are labelled sRGB.
use anyhow::{bail, Context, Result};
use image::{DynamicImage, RgbaImage};
use moxcms::{ColorProfile, DataColorSpace, Layout};

pub(super) fn to_srgb(image: DynamicImage, profile: Option<&[u8]>) -> Result<DynamicImage> {
    let Some(bytes) = profile.filter(|bytes| !bytes.is_empty()) else {
        return Ok(image);
    };
    if bytes.len() > 16 * 1024 * 1024 {
        bail!("Perfil ICC excede 16 MiB");
    }
    let profile = ColorProfile::new_from_slice(bytes).context("Perfil ICC inválido")?;
    let (source, layout) = match profile.color_space {
        DataColorSpace::Rgb => (image.to_rgba8().into_raw(), Layout::Rgba),
        DataColorSpace::Gray => (image.to_luma_alpha8().into_raw(), Layout::GrayAlpha),
        _ => bail!("Espaço ICC de origem não suportado para conversão fiel para sRGB"),
    };
    let (w, h) = (image.width(), image.height());
    let mut output = RgbaImage::new(w, h);
    let transform = profile
        .create_transform_8bit(
            layout,
            &ColorProfile::new_srgb(),
            Layout::Rgba,
            Default::default(),
        )
        .context("Não foi possível criar a transformação ICC para sRGB")?;
    transform
        .transform(&source, output.as_mut())
        .context("Falha na conversão de cor ICC")?;
    Ok(DynamicImage::ImageRgba8(output))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wide_gamut_profiles_change_pixels_and_preserve_alpha() {
        for profile in [
            ColorProfile::new_display_p3(),
            ColorProfile::new_adobe_rgb(),
        ] {
            let bytes = profile.encode().unwrap();
            let image = DynamicImage::ImageRgba8(RgbaImage::from_pixel(
                2,
                2,
                image::Rgba([160, 85, 60, 170]),
            ));
            let converted = to_srgb(image, Some(&bytes)).unwrap().to_rgba8();
            let pixel = converted.get_pixel(0, 0).0;
            assert_ne!(&pixel[..3], &[160, 85, 60]);
            assert_eq!(pixel[3], 170);
        }
        assert!(to_srgb(DynamicImage::new_rgb8(1, 1), Some(b"invalid")).is_err());
    }
}

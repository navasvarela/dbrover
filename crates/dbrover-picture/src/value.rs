//! An SVG kept in a database's cell, drawn as pixels for the value panel (W19d,
//! `docs/value-viewers.md`, "The image view"). Nothing it refers to outside itself is loaded:
//! an `<image>` naming a file or a link is left out, as the panel never fetches anything a
//! value names.

use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{ImageHrefResolver, Options, Tree};

use crate::{Fonts, MAX_PIXELS, PngError};

/// Pixels as resvg draws them: RGBA, premultiplied by alpha, row by row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Draws `svg` at its own size, or smaller so it stays within [`MAX_PIXELS`].
///
/// # Errors
///
/// [`PngError::Svg`] if `svg` isn't SVG, and [`PngError::TooLarge`] for one with no size.
pub fn svg_pixels(svg: &str, fonts: &Fonts) -> Result<Pixels, PngError> {
    let mut options = Options {
        font_family: fonts.fallback_family.to_owned(),
        image_href_resolver: ImageHrefResolver {
            resolve_data: ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _| None),
        },
        ..Options::default()
    };
    for file in &fonts.files {
        options.fontdb_mut().load_font_data(file.to_vec());
    }
    let tree = Tree::from_str(svg, &options)?;
    let size = tree.size().to_int_size();
    let pixels = u64::from(size.width()) * u64::from(size.height());
    // Fits the drawing within the limit, keeping its proportions.
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let scale = if pixels > MAX_PIXELS {
        (MAX_PIXELS as f64 / pixels as f64).sqrt() as f32
    } else {
        1.0
    };
    let too_large = || PngError::TooLarge {
        width: size.width(),
        height: size.height(),
    };
    let scaled = size.scale_by(scale).ok_or_else(too_large)?;
    let mut pixmap = Pixmap::new(scaled.width(), scaled.height()).ok_or_else(too_large)?;
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Ok(Pixels {
        width: pixmap.width(),
        height: pixmap.height(),
        rgba: pixmap.take(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_an_svg_at_its_own_size() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2">
            <rect width="4" height="2" fill="#ff0000"/></svg>"##;
        let pixels = svg_pixels(svg, &Fonts::bundled()).unwrap();
        assert_eq!((pixels.width, pixels.height), (4, 2));
        assert_eq!(&pixels.rgba[..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn leaves_out_images_it_would_have_to_load_from_elsewhere() {
        let red = r#"<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2">
            <rect width="2" height="2" fill="red"/></svg>"#;
        let png = std::env::temp_dir().join(format!("dbrover-value-{}.png", std::process::id()));
        std::fs::write(&png, crate::png(red, 1.0, &Fonts::bundled()).unwrap()).unwrap();
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"
               width="2" height="2"><image width="2" height="2" xlink:href="{}"/></svg>"#,
            png.display()
        );
        let pixels = svg_pixels(&svg, &Fonts::bundled()).unwrap();
        std::fs::remove_file(&png).unwrap();
        assert!(
            pixels.rgba.iter().all(|&channel| channel == 0),
            "nothing is drawn"
        );
    }

    #[test]
    fn refuses_what_isnt_svg() {
        assert!(matches!(
            svg_pixels("<html/>", &Fonts::bundled()),
            Err(PngError::Svg(_))
        ));
    }
}

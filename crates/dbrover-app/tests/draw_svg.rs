//! `dbrover draw-svg` as the value panel runs it: the real binary, started through
//! `dbrover_picture::svg_pixels_apart`. The tests of the app itself draw in their own process,
//! which isn't DbRover.

use std::process::Command;

use dbrover_picture::{ApartError, svg_pixels_apart};

fn draw(svg: &str) -> Result<dbrover_picture::Pixels, ApartError> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_dbrover"));
    command.arg("draw-svg");
    svg_pixels_apart(command, svg)
}

#[test]
fn draws_an_svg_and_says_why_it_cant_draw_another() {
    let red = r##"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="200">
        <rect width="300" height="200" fill="#ff0000"/></svg>"##;
    let pixels = draw(red).unwrap();
    assert_eq!((pixels.width, pixels.height), (300, 200));
    assert_eq!(pixels.rgba.len(), 300 * 200 * 4);
    assert_eq!(&pixels.rgba[..4], &[255, 0, 0, 255]);

    assert!(matches!(draw("<html/>"), Err(ApartError::Refused(_))));
}

#[test]
fn a_process_that_stops_without_a_picture_is_an_error() {
    let clip = |id: &str, by: &str| {
        format!(
            r#"<clipPath id="{id}"><rect width="9" height="9" clip-path="url(#{by})"/></clipPath>"#
        )
    };
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">{}{}{}
           <rect width="10" height="10" clip-path="url(#a)"/></svg>"#,
        clip("a", "b"),
        clip("b", "c"),
        clip("c", "a"),
    );
    assert!(matches!(draw(&svg), Err(ApartError::Stopped)));
}

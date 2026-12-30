//! The value panel's image view (W19d, `docs/value-viewers.md`, "The image view"): a picture
//! fitted to the panel, zoomed and moved by hand, over a checkerboard where it is transparent.
//! Decoding happens off the UI thread, within limits, so a huge or hostile file can neither
//! hold the app nor exhaust its memory.

use std::io::Cursor;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use dbrover_core::Format;
use egui::{Color32, ColorImage, Rect, Sense, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, RgbaImage};

/// The widest and tallest image decoded: past it a decoder refuses before allocating.
const MAX_SIDE: u32 = 16_384;
/// The most memory a decoder may hold, the image itself included.
const MAX_ALLOC_BYTES: u64 = 512 << 20;
/// How much each zoom step scales by, and the smallest and largest scales.
const ZOOM_STEP: f32 = 1.25;
const MIN_SCALE: f32 = 1.0 / 64.0;
const MAX_SCALE: f32 = 64.0;
/// The side of a checkerboard square behind transparent pixels, in points.
const CHECKER: f32 = 8.0;

/// What an image is drawn from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageSource {
    /// An image file's bytes, of a format with a decoder.
    Raster { bytes: Vec<u8>, format: Format },
    /// An SVG's text.
    Svg(String),
}

/// The image format `image` decodes `format` with; `None` for one DbRover names but doesn't
/// draw (AVIF, HEIC, TIFF) or that isn't an image.
pub fn drawn(format: Format) -> Option<image::ImageFormat> {
    match format {
        Format::Png => Some(image::ImageFormat::Png),
        Format::Jpeg => Some(image::ImageFormat::Jpeg),
        Format::Gif => Some(image::ImageFormat::Gif),
        Format::WebP => Some(image::ImageFormat::WebP),
        Format::Bmp => Some(image::ImageFormat::Bmp),
        Format::Ico => Some(image::ImageFormat::Ico),
        Format::Avif
        | Format::Heic
        | Format::Tiff
        | Format::Pdf
        | Format::Gzip
        | Format::Zstd
        | Format::Zip
        | Format::Bzip2
        | Format::Xz
        | Format::Parquet
        | Format::SqliteDatabase => None,
    }
}

/// `source` as pixels: a GIF's or WebP's first frame, a JPEG turned the way its orientation
/// says.
///
/// # Errors
///
/// Why it couldn't be drawn: a format without a decoder, past the limits, or not an image.
pub fn decode(source: &ImageSource) -> Result<ColorImage, String> {
    match source {
        ImageSource::Raster { bytes, format } => decode_raster(bytes, *format),
        ImageSource::Svg(svg) => {
            let pixels = dbrover_picture::svg_pixels(svg, &dbrover_picture::Fonts::bundled())
                .map_err(|error| error.to_string())?;
            let size = [pixels.width as usize, pixels.height as usize];
            Ok(ColorImage::from_rgba_premultiplied(size, &pixels.rgba))
        }
    }
}

fn decode_raster(bytes: &[u8], format: Format) -> Result<ColorImage, String> {
    let image_format =
        drawn(format).ok_or_else(|| format!("DbRover doesn't draw {}s.", format.name()))?;
    let mut reader = ImageReader::with_format(Cursor::new(bytes), image_format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_ALLOC_BYTES);
    reader.limits(limits);
    let unreadable = |error: image::ImageError| format!("It can't be drawn: {error}.");
    let mut decoder = reader.into_decoder().map_err(unreadable)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).map_err(unreadable)?;
    image.apply_orientation(orientation);
    let rgba = image.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

/// A decoded image, with what is drawn of it.
struct Decoded {
    image: ColorImage,
    /// `image` made smaller, if a side of it is longer than a texture's may be.
    reduced: Option<ColorImage>,
}

/// `image` reduced to `max_side` pixels at its longest, or `None` if it fits already. egui stops
/// the program when it is given a texture larger than the graphics card takes.
fn reduced(image: &ColorImage, max_side: usize) -> Option<ColorImage> {
    let [width, height] = image.size;
    let longest = width.max(height);
    if longest <= max_side {
        return None;
    }
    let shortened = |side: usize| u32::try_from((side * max_side / longest).max(1)).ok();
    let pixels = RgbaImage::from_raw(
        u32::try_from(width).ok()?,
        u32::try_from(height).ok()?,
        image.as_raw().to_vec(),
    )?;
    let small = image::imageops::thumbnail(&pixels, shortened(width)?, shortened(height)?);
    let size = [small.width() as usize, small.height() as usize];
    Some(ColorImage::from_rgba_premultiplied(size, small.as_raw()))
}

/// How the image is scaled.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Zoom {
    /// Fitted to the panel, never enlarged past its own size.
    #[default]
    Fit,
    /// So many screen points to a pixel.
    Scale(f32),
}

/// The image view's state for the cell shown: the decoded image, the zoom, and how far it was
/// dragged.
#[derive(Default)]
pub struct ImageState {
    decoding: Decoding,
    zoom: Zoom,
    pan: Vec2,
}

#[derive(Default)]
enum Decoding {
    #[default]
    NotStarted,
    Pending(Receiver<Result<Decoded, String>>),
    Ready {
        texture: TextureHandle,
        /// Kept for **Copy**, which hands the clipboard pixels.
        image: ColorImage,
    },
    Failed(String),
}

impl ImageState {
    /// The decoded image, for **Copy**.
    pub fn image(&self) -> Option<&ColorImage> {
        match &self.decoding {
            Decoding::Ready { image, .. } => Some(image),
            Decoding::NotStarted | Decoding::Pending(_) | Decoding::Failed(_) => None,
        }
    }

    /// Starts decoding `source` on a thread of its own, the first time the view is shown.
    fn start(&mut self, ui: &Ui, source: ImageSource) {
        let (sender, receiver) = mpsc::channel();
        let ctx = ui.ctx().clone();
        let max_side = ctx.input(|input| input.max_texture_side);
        std::thread::spawn(move || {
            let decoded = decode(&source).map(|image| Decoded {
                reduced: reduced(&image, max_side),
                image,
            });
            // The receiver is gone if the panel moved on; the image is then not wanted.
            let _ = sender.send(decoded);
            ctx.request_repaint();
        });
        self.decoding = Decoding::Pending(receiver);
    }

    /// Takes the decoded image, once the thread has it.
    fn receive(&mut self, ui: &Ui) {
        let Decoding::Pending(receiver) = &self.decoding else {
            return;
        };
        self.decoding = match receiver.try_recv() {
            Ok(Ok(Decoded { image, reduced })) => Decoding::Ready {
                texture: ui.ctx().load_texture(
                    "value_image",
                    reduced.unwrap_or_else(|| image.clone()),
                    TextureOptions::LINEAR,
                ),
                image,
            },
            Ok(Err(error)) => Decoding::Failed(error),
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                Decoding::Failed("The decoder stopped without an image.".to_owned())
            }
        };
    }
}

/// Draws the image from `source`, decoding it the first time, with Fit, 100%, − and +.
pub fn show(ui: &mut Ui, source: impl FnOnce() -> ImageSource, state: &mut ImageState) {
    if matches!(state.decoding, Decoding::NotStarted) {
        state.start(ui, source());
    }
    state.receive(ui);
    let (texture, size) = match &state.decoding {
        Decoding::NotStarted | Decoding::Pending(_) => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Drawing…");
            });
            return;
        }
        Decoding::Failed(error) => {
            ui.colored_label(ui.visuals().error_fg_color, error);
            ui.weak("Show as › Hex shows its bytes.");
            return;
        }
        Decoding::Ready { texture, image } => (texture.clone(), pixel_size(image)),
    };
    zoom_bar(ui, state, size);
    let (area, response) = ui.allocate_exact_size(ui.available_size(), Sense::drag());
    if response.dragged() {
        state.pan += response.drag_delta();
    }
    if response.double_clicked() {
        *state = ImageState {
            zoom: Zoom::Fit,
            pan: Vec2::ZERO,
            ..std::mem::take(state)
        };
    }
    let zoom_delta = ui.input(|input| input.zoom_delta());
    if response.hovered() && zoom_delta != 1.0 {
        let scale = scale(state.zoom, size, area.size()) * zoom_delta;
        state.zoom = Zoom::Scale(scale.clamp(MIN_SCALE, MAX_SCALE));
    }
    let shown = size * scale(state.zoom, size, area.size());
    let rect = Rect::from_center_size(area.center() + state.pan, shown);
    let painter = ui.painter_at(area);
    checkerboard(&painter, rect.intersect(area));
    painter.image(
        texture.id(),
        rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
}

/// The image's own size, whatever the texture's.
#[allow(clippy::cast_precision_loss)]
fn pixel_size(image: &ColorImage) -> Vec2 {
    vec2(image.width() as f32, image.height() as f32)
}

/// Fit, 100%, − and +, and the image's size in pixels.
fn zoom_bar(ui: &mut Ui, state: &mut ImageState, size: Vec2) {
    ui.horizontal(|ui| {
        let available = ui.available_size();
        if ui
            .selectable_label(state.zoom == Zoom::Fit, "Fit")
            .clicked()
        {
            state.zoom = Zoom::Fit;
            state.pan = Vec2::ZERO;
        }
        if ui
            .selectable_label(state.zoom == Zoom::Scale(1.0), "100%")
            .clicked()
        {
            state.zoom = Zoom::Scale(1.0);
        }
        let current = scale(state.zoom, size, available);
        if ui.button("−").on_hover_text("Zoom out").clicked() {
            state.zoom = Zoom::Scale((current / ZOOM_STEP).max(MIN_SCALE));
        }
        if ui.button("+").on_hover_text("Zoom in").clicked() {
            state.zoom = Zoom::Scale((current * ZOOM_STEP).min(MAX_SCALE));
        }
        // Whole pixels, which an image's size always is.
        #[allow(clippy::cast_possible_truncation)]
        ui.weak(format!("{} × {} pixels", size.x as u32, size.y as u32));
    });
}

/// Screen points per pixel: fitted to `area` without enlarging, or as chosen.
fn scale(zoom: Zoom, size: Vec2, area: Vec2) -> f32 {
    match zoom {
        Zoom::Fit if size.x > 0.0 && size.y > 0.0 => {
            (area.x / size.x).min(area.y / size.y).min(1.0)
        }
        Zoom::Fit => 1.0,
        Zoom::Scale(scale) => scale,
    }
}

/// Light and dark squares, which show through an image's transparent pixels.
fn checkerboard(painter: &egui::Painter, rect: Rect) {
    let (light, dark) = (Color32::from_gray(235), Color32::from_gray(205));
    painter.rect_filled(rect, 0.0, light);
    let columns = (rect.width() / CHECKER).ceil() as usize;
    let rows = (rect.height() / CHECKER).ceil() as usize;
    for row in 0..rows {
        for column in (row % 2..columns).step_by(2) {
            #[allow(clippy::cast_precision_loss)]
            let min = rect.min + vec2(column as f32 * CHECKER, row as f32 * CHECKER);
            let square = Rect::from_min_size(min, Vec2::splat(CHECKER)).intersect(rect);
            painter.rect_filled(square, 0.0, dark);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encoded(format: image::ImageFormat, width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]));
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(image)
            .write_to(&mut bytes, format)
            .unwrap();
        bytes.into_inner()
    }

    #[test]
    fn decodes_each_format_it_draws() {
        for (format, image_format) in [
            (Format::Png, image::ImageFormat::Png),
            (Format::Gif, image::ImageFormat::Gif),
            (Format::Bmp, image::ImageFormat::Bmp),
            (Format::Ico, image::ImageFormat::Ico),
            (Format::WebP, image::ImageFormat::WebP),
        ] {
            let bytes = encoded(image_format, 3, 2);
            assert_eq!(Format::recognise(&bytes), Some(format), "{format:?}");
            let image = decode(&ImageSource::Raster { bytes, format }).unwrap();
            assert_eq!(image.size, [3, 2], "{format:?}");
        }
    }

    #[test]
    fn refuses_a_header_past_the_limits_and_a_format_it_doesnt_draw() {
        // A PNG header claiming 100,000 × 100,000 pixels, and nothing after it.
        let mut huge = encoded(image::ImageFormat::Png, 1, 1);
        huge[16..20].copy_from_slice(&100_000_u32.to_be_bytes());
        huge[20..24].copy_from_slice(&100_000_u32.to_be_bytes());
        let error = decode(&ImageSource::Raster {
            bytes: huge,
            format: Format::Png,
        })
        .unwrap_err();
        assert!(error.starts_with("It can't be drawn"), "{error}");

        let error = decode(&ImageSource::Raster {
            bytes: vec![0; 16],
            format: Format::Tiff,
        })
        .unwrap_err();
        assert_eq!(error, "DbRover doesn't draw TIFF images.");
    }

    #[test]
    fn draws_an_svg() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="5" height="4"/>"#;
        let image = decode(&ImageSource::Svg(svg.to_owned())).unwrap();
        assert_eq!(image.size, [5, 4]);
    }

    /// egui's own limit in a context with no window is 2,048.
    #[test]
    fn shows_an_image_too_large_for_a_texture_reduced_and_keeps_it_whole() {
        let mut state = ImageState::default();
        let ctx = egui::Context::default();
        let bytes = encoded(image::ImageFormat::Png, 5_000, 3);
        while !matches!(state.decoding, Decoding::Ready { .. }) {
            let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
                let source = || ImageSource::Raster {
                    bytes: bytes.clone(),
                    format: Format::Png,
                };
                show(ui, source, &mut state);
            });
            frame.textures_delta.clear();
            std::thread::yield_now();
        }

        let Decoding::Ready { texture, image } = &state.decoding else {
            unreachable!("the loop ends once it is ready");
        };
        assert_eq!(texture.size(), [2_048, 1]);
        assert_eq!(image.size, [5_000, 3]);
        assert_eq!(state.image().map(pixel_size), Some(vec2(5_000.0, 3.0)));
    }

    #[test]
    fn reduces_an_image_only_past_the_limit() {
        let image = |size: [usize; 2]| ColorImage::filled(size, Color32::from_rgb(10, 20, 30));
        assert!(reduced(&image([64, 64]), 64).is_none());
        let small = reduced(&image([200, 100]), 50).unwrap();
        assert_eq!(small, image([50, 25]));
    }

    #[test]
    fn fits_without_enlarging() {
        let size = vec2(400.0, 200.0);
        assert_eq!(scale(Zoom::Fit, size, vec2(200.0, 200.0)), 0.5);
        assert_eq!(scale(Zoom::Fit, size, vec2(800.0, 800.0)), 1.0);
        assert_eq!(scale(Zoom::Scale(2.0), size, vec2(10.0, 10.0)), 2.0);
    }
}

//! The value panel's map tiles as the app holds them (W19g): textures kept in egui's memory,
//! so every console's map shares them, and the tiles a map wants, which the app asks the engine
//! for once a frame. Nothing is asked unless the user chose a map background.

use std::collections::HashMap;
use std::io::Cursor;

use dbrover_store::MapBackground;
use egui::{ColorImage, Context, Id, TextureHandle, TextureId, TextureOptions};
use image::{ImageReader, Limits};

/// The URL of OpenStreetMap's standard tiles, and the attribution their policy asks for.
const OPENSTREETMAP_URL: &str = "https://tile.openstreetmap.org/{z}/{x}/{y}.png";
const OPENSTREETMAP_ATTRIBUTION: &str = "© OpenStreetMap contributors";

/// The most tiles kept as textures: a few screens' worth at every zoom. Past it they are
/// dropped and asked for again, from the engine's disk cache.
const MAX_TEXTURES: usize = 512;

/// The widest and tallest tile drawn: twice what servers send for a high-density screen. egui
/// stops the program when it is given a texture larger than the graphics card takes, which is
/// 2,048 at the least.
const MAX_TILE_SIDE: u32 = 1_024;

/// A tile server, from **Settings › Value panel › Map background**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Basemap {
    /// With `{z}`, `{x}` and `{y}`.
    pub url: String,
    pub attribution: String,
}

impl Basemap {
    /// The tile server the setting names; `None` for plain axes.
    pub fn from_setting(background: &MapBackground) -> Option<Self> {
        match background {
            MapBackground::None => None,
            MapBackground::OpenStreetMap => Some(Self {
                url: OPENSTREETMAP_URL.to_owned(),
                attribution: OPENSTREETMAP_ATTRIBUTION.to_owned(),
            }),
            MapBackground::TileServer { url, attribution } => Some(Self {
                url: url.clone(),
                attribution: attribution.clone(),
            }),
        }
    }

    /// The tile at zoom `z`, column `x` and row `y`.
    pub fn tile_url(&self, z: u32, x: u32, y: u32) -> String {
        self.url
            .replace("{z}", &z.to_string())
            .replace("{x}", &x.to_string())
            .replace("{y}", &y.to_string())
    }
}

/// A tile, as a map draws it.
pub enum TileView {
    Ready(TextureId),
    /// Asked for, not here yet.
    Pending,
    /// The server didn't give it: drawn grey.
    Missing,
}

#[derive(Clone)]
enum Tile {
    Pending,
    Ready(TextureHandle),
    Missing,
}

#[derive(Clone, Default)]
struct TileCache {
    tiles: HashMap<String, Tile>,
    wanted: Vec<String>,
}

fn cache_id() -> Id {
    Id::new("value_panel_map_tiles")
}

/// The tile at `url`, asked for if it hasn't been.
pub fn tile(ctx: &Context, url: &str) -> TileView {
    ctx.data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<TileCache>(cache_id());
        match cache.tiles.get(url) {
            Some(Tile::Ready(texture)) => TileView::Ready(texture.id()),
            Some(Tile::Missing) => TileView::Missing,
            Some(Tile::Pending) => TileView::Pending,
            None => {
                cache.tiles.insert(url.to_owned(), Tile::Pending);
                cache.wanted.push(url.to_owned());
                TileView::Pending
            }
        }
    })
}

/// The tiles maps asked for since the last call, for the engine to fetch.
pub fn take_wanted(ctx: &Context) -> Vec<String> {
    ctx.data_mut(|data| {
        std::mem::take(&mut data.get_temp_mut_or_default::<TileCache>(cache_id()).wanted)
    })
}

/// A tile the engine fetched, or why it couldn't.
pub fn receive(ctx: &Context, url: &str, result: &Result<Vec<u8>, String>) {
    let tile = match result.as_ref().map(|bytes| decode(bytes)) {
        Ok(Some(image)) => Tile::Ready(ctx.load_texture(url, image, TextureOptions::LINEAR)),
        Ok(None) | Err(_) => Tile::Missing,
    };
    ctx.data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<TileCache>(cache_id());
        if cache.tiles.len() >= MAX_TEXTURES {
            cache.tiles.retain(|_, tile| matches!(tile, Tile::Pending));
        }
        cache.tiles.insert(url.to_owned(), tile);
    });
    ctx.request_repaint();
}

/// A tile's pixels: a PNG or a JPEG, as tile servers send them, of [`MAX_TILE_SIDE`] at most.
fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_TILE_SIDE);
    limits.max_image_height = Some(MAX_TILE_SIDE);
    reader.limits(limits);
    let image = reader.decode().ok()?.to_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, image.as_raw()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_each_background_and_its_tiles() {
        assert_eq!(Basemap::from_setting(&MapBackground::None), None);
        let osm = Basemap::from_setting(&MapBackground::OpenStreetMap).unwrap();
        assert_eq!(
            osm.tile_url(3, 4, 2),
            "https://tile.openstreetmap.org/3/4/2.png"
        );
        assert_eq!(osm.attribution, "© OpenStreetMap contributors");
    }

    #[test]
    fn asks_for_a_tile_once_and_keeps_what_comes() {
        let ctx = Context::default();
        let url = "https://tiles.test/1/0/0.png";
        assert!(matches!(tile(&ctx, url), TileView::Pending));
        assert!(matches!(tile(&ctx, url), TileView::Pending));
        assert_eq!(take_wanted(&ctx), [url]);
        assert!(take_wanted(&ctx).is_empty());
        receive(&ctx, url, &Err("offline".to_owned()));
        assert!(matches!(tile(&ctx, url), TileView::Missing));
    }

    #[test]
    fn leaves_out_a_tile_too_large_for_a_texture() {
        let png = |width: u32, height: u32| {
            let mut bytes = Cursor::new(Vec::new());
            image::RgbaImage::new(width, height)
                .write_to(&mut bytes, image::ImageFormat::Png)
                .unwrap();
            bytes.into_inner()
        };
        let ctx = Context::default();
        let received = |width: u32, height: u32| {
            let url = format!("https://tiles.test/{width}/{height}.png");
            receive(&ctx, &url, &Ok(png(width, height)));
            tile(&ctx, &url)
        };
        assert!(matches!(received(512, 512), TileView::Ready(_)));
        assert!(matches!(
            received(MAX_TILE_SIDE, MAX_TILE_SIDE),
            TileView::Ready(_)
        ));
        assert!(matches!(received(20_000, 1), TileView::Missing));
        assert!(matches!(received(1, 20_000), TileView::Missing));
    }
}

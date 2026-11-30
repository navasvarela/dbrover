//! Map tiles for the value panel's basemap (W19g, `docs/value-viewers.md`, "The basemap, when
//! asked"): fetched only when the user chose a tile server, at most two at a time, and kept on
//! disk up to [`CACHE_LIMIT_BYTES`], the oldest going first.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use std::hash::{DefaultHasher, Hash, Hasher};

use tokio::sync::Semaphore;

use crate::Event;
use crate::events::EventSink;

/// How long one tile may take. A slow tile is left grey rather than holding up the others.
const TIMEOUT: Duration = Duration::from_secs(15);
/// The most the tile cache keeps on disk: a few thousand tiles, enough to move around a city
/// at every zoom without asking the server again (question 8).
pub const CACHE_LIMIT_BYTES: u64 = 100 * 1000 * 1000;
/// OpenStreetMap's tile usage policy asks for no more than two connections at a time.
const AT_ONCE: usize = 2;

/// Where tiles come from: the user's tile server, or a stand-in in tests.
pub trait TileSource: Send + Sync {
    /// The tile at `url`'s bytes. Blocking: the engine calls it on its blocking pool.
    ///
    /// # Errors
    ///
    /// Why the tile couldn't be fetched, as the map's message says it.
    fn fetch(&self, url: &str) -> Result<Vec<u8>, String>;
}

/// Tiles over HTTP, with a User-Agent naming DbRover, as tile servers' terms ask.
pub struct HttpTiles {
    agent: ureq::Agent,
}

impl HttpTiles {
    pub fn new(user_agent: &str) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            .user_agent(user_agent)
            .build()
            .into();
        Self { agent }
    }
}

impl TileSource for HttpTiles {
    fn fetch(&self, url: &str) -> Result<Vec<u8>, String> {
        let mut response = self
            .agent
            .get(url)
            .call()
            .map_err(|error| error.to_string())?;
        response
            .body_mut()
            .with_config()
            .limit(TILE_LIMIT_BYTES)
            .read_to_vec()
            .map_err(|error| error.to_string())
    }
}

/// The largest tile accepted: a 256-pixel PNG is tens of kilobytes; a server that answers with
/// more isn't sending a tile.
const TILE_LIMIT_BYTES: u64 = 4 * 1024 * 1024;

/// The engine's tiles: their source, the folder they are kept in, and how many are fetched at
/// once.
#[derive(Clone)]
pub(crate) struct Tiles {
    source: Arc<dyn TileSource>,
    folder: PathBuf,
    at_once: Arc<Semaphore>,
}

impl Tiles {
    pub(crate) fn new(source: Arc<dyn TileSource>, folder: PathBuf) -> Self {
        Self {
            source,
            folder,
            at_once: Arc::new(Semaphore::new(AT_ONCE)),
        }
    }

    /// Answers with [`Event::TileFetched`]: from the cache if it has the tile, else from the
    /// source, kept for next time.
    pub(crate) async fn fetch(self, url: String, events: EventSink) {
        let task_url = url.clone();
        let at_once = Arc::clone(&self.at_once);
        let result = match at_once.acquire().await {
            Ok(_permit) => tokio::task::spawn_blocking(move || self.fetch_blocking(&task_url))
                .await
                .map_err(|error| error.to_string())
                .and_then(|fetched| fetched),
            Err(error) => Err(error.to_string()),
        };
        if let Err(error) = &result {
            tracing::debug!("no map tile from {url}: {error}");
        }
        events.send(Event::TileFetched { url, result });
    }

    fn fetch_blocking(&self, url: &str) -> Result<Vec<u8>, String> {
        let path = self.folder.join(file_name(url));
        if let Ok(bytes) = std::fs::read(&path) {
            return Ok(bytes);
        }
        let bytes = self.source.fetch(url)?;
        if let Err(error) = keep(&self.folder, &path, &bytes) {
            tracing::debug!(
                "couldn't keep a map tile in {}: {error}",
                self.folder.display()
            );
        }
        Ok(bytes)
    }
}

/// A tile's file name: a hash of its URL, so any server's URLs make safe names. The standard
/// library's hasher may change between Rust releases; that only costs fetching the tiles again.
fn file_name(url: &str) -> String {
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    format!("{:016x}.tile", hasher.finish())
}

/// Writes the tile, then drops the oldest tiles while the folder holds more than
/// [`CACHE_LIMIT_BYTES`].
fn keep(folder: &Path, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    std::fs::write(path, bytes)?;
    trim(folder, CACHE_LIMIT_BYTES)
}

fn trim(folder: &Path, limit: u64) -> std::io::Result<()> {
    let mut tiles: Vec<(std::time::SystemTime, u64, PathBuf)> = std::fs::read_dir(folder)?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            Some((metadata.modified().ok()?, metadata.len(), entry.path()))
        })
        .collect();
    let mut total: u64 = tiles.iter().map(|(_, length, _)| length).sum();
    tiles.sort();
    for (_, length, path) in tiles {
        if total <= limit {
            break;
        }
        std::fs::remove_file(path)?;
        total -= length;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Counts what it was asked for.
    #[derive(Default)]
    struct CountingSource {
        asked: Mutex<Vec<String>>,
    }

    impl TileSource for CountingSource {
        fn fetch(&self, url: &str) -> Result<Vec<u8>, String> {
            self.asked.lock().unwrap().push(url.to_owned());
            Ok(url.as_bytes().to_vec())
        }
    }

    #[test]
    fn fetches_a_tile_once_and_keeps_it() {
        let dir = tempfile::tempdir().unwrap();
        let source = Arc::new(CountingSource::default());
        let tiles = Tiles::new(source.clone(), dir.path().join("tiles"));
        let url = "https://tiles.example.com/3/4/2.png";
        assert_eq!(tiles.fetch_blocking(url).unwrap(), url.as_bytes());
        assert_eq!(tiles.fetch_blocking(url).unwrap(), url.as_bytes());
        assert_eq!(
            source.asked.lock().unwrap().len(),
            1,
            "the second came from the cache"
        );
    }

    #[test]
    fn drops_the_oldest_tiles_past_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        for (index, name) in ["old", "middle", "new"].iter().enumerate() {
            let path = dir.path().join(name);
            std::fs::write(&path, [0; 10]).unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            let when = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(index as u64 * 60);
            file.set_modified(when).unwrap();
        }
        trim(dir.path(), 20).unwrap();
        let mut left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["middle", "new"]);
    }
}

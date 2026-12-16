//! Read-only connection pool for MBTiles (SQLite) archives.
//!
//! A single map viewport issues dozens of parallel tile requests. Opening the
//! SQLite file and re-reading its metadata for every tile is wasteful, so idle
//! read-only connections and the archive's tile format are kept per archive
//! and reused. Entries are keyed by a file fingerprint (size + mtime) so a
//! replaced or re-downloaded archive is never served from stale handles.

use rusqlite::{Connection, OpenFlags};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

/// Maximum idle connections retained per archive.
const MAX_IDLE_PER_ARCHIVE: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Fingerprint {
    len: u64,
    modified: Option<SystemTime>,
}

struct ArchiveEntry {
    fingerprint: Fingerprint,
    format: String,
    idle: Vec<Connection>,
}

/// A checked-out connection plus what is needed to return it to the pool.
pub struct PooledConnection {
    pub conn: Connection,
    pub format: String,
    path: PathBuf,
    fingerprint: Fingerprint,
}

#[derive(Default)]
pub struct MbtilesPool {
    archives: Mutex<HashMap<PathBuf, ArchiveEntry>>,
}

impl MbtilesPool {
    pub fn new() -> Self {
        Self::default()
    }

    /// Take an idle connection for `path`, or open a new one.
    ///
    /// Blocking: call from `spawn_blocking`.
    pub fn checkout(&self, path: &Path) -> rusqlite::Result<PooledConnection> {
        let fingerprint = fingerprint(path)?;

        {
            let mut archives = self.lock();
            if let Some(entry) = archives.get_mut(path) {
                if entry.fingerprint == fingerprint {
                    if let Some(conn) = entry.idle.pop() {
                        return Ok(PooledConnection {
                            conn,
                            format: entry.format.clone(),
                            path: path.to_path_buf(),
                            fingerprint,
                        });
                    }
                    let format = entry.format.clone();
                    drop(archives);
                    return Ok(PooledConnection {
                        conn: open_read_only(path)?,
                        format,
                        path: path.to_path_buf(),
                        fingerprint,
                    });
                }
                // Archive changed on disk: drop the stale handles.
                archives.remove(path);
            }
        }

        let conn = open_read_only(path)?;
        let format = read_format(&conn);

        self.lock()
            .entry(path.to_path_buf())
            .or_insert_with(|| ArchiveEntry {
                fingerprint,
                format: format.clone(),
                idle: Vec::new(),
            });

        Ok(PooledConnection {
            conn,
            format,
            path: path.to_path_buf(),
            fingerprint,
        })
    }

    /// Return a connection for reuse. Dropped if the archive changed meanwhile
    /// or the pool for this archive is full.
    pub fn checkin(&self, pooled: PooledConnection) {
        let mut archives = self.lock();
        if let Some(entry) = archives.get_mut(&pooled.path) {
            if entry.fingerprint == pooled.fingerprint && entry.idle.len() < MAX_IDLE_PER_ARCHIVE {
                entry.idle.push(pooled.conn);
            }
        }
    }

    #[cfg(test)]
    fn idle_count(&self, path: &Path) -> usize {
        self.lock().get(path).map(|entry| entry.idle.len()).unwrap_or(0)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, ArchiveEntry>> {
        self.archives
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn fingerprint(path: &Path) -> rusqlite::Result<Fingerprint> {
    let metadata = std::fs::metadata(path).map_err(|error| {
        rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CANTOPEN),
            Some(error.to_string()),
        )
    })?;
    Ok(Fingerprint {
        len: metadata.len(),
        modified: metadata.modified().ok(),
    })
}

/// The archive's tile format, normalised to lower case (`pbf`, `png`, `jpg`,
/// `webp`, …).
///
/// MBTiles 1.0/1.1 archives (and some converters) have no `format` row; the
/// format is then sniffed from the first tile's magic bytes, so a raster
/// archive is not served as vector tiles. An empty archive defaults to `pbf`.
fn read_format(conn: &Connection) -> String {
    let declared = conn
        .query_row(
            "SELECT value FROM metadata WHERE name = 'format' LIMIT 1",
            [],
            |row| row.get::<_, String>(0),
        )
        .ok()
        .map(|value| normalize_format(&value))
        .filter(|value| !value.is_empty());
    if let Some(format) = declared {
        return format;
    }
    conn.query_row("SELECT tile_data FROM tiles LIMIT 1", [], |row| {
        row.get::<_, Vec<u8>>(0)
    })
    .ok()
    .and_then(|data| sniff_tile_format(&data))
    .unwrap_or("pbf")
    .to_string()
}

fn normalize_format(value: &str) -> String {
    match value.trim().to_ascii_lowercase().as_str() {
        "jpeg" => "jpg".to_string(),
        "image/png" => "png".to_string(),
        "image/jpeg" | "image/jpg" => "jpg".to_string(),
        "image/webp" => "webp".to_string(),
        "application/x-protobuf" | "application/vnd.mapbox-vector-tile" => "pbf".to_string(),
        other => other.to_string(),
    }
}

/// Recognise a tile's format from its first bytes.
pub fn sniff_tile_format(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if data.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("jpg")
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        Some("webp")
    } else if data.starts_with(&[0x1f, 0x8b]) {
        // Gzip-compressed Mapbox Vector Tile, the common case for `pbf`.
        Some("pbf")
    } else {
        None
    }
}

fn open_read_only(path: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_archive(path: &Path, format: &str) {
        let conn = Connection::open(path).expect("create archive");
        conn.execute_batch(
            "CREATE TABLE metadata (name TEXT, value TEXT);
             CREATE TABLE tiles (zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_data BLOB);",
        )
        .expect("create schema");
        conn.execute("INSERT INTO metadata VALUES ('format', ?1)", [format])
            .expect("insert format");
    }

    #[test]
    fn reuses_connections_and_caches_format() {
        let dir = std::env::temp_dir().join(format!("fyr-mbtiles-pool-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create dir");
        let path = dir.join("atlas.mbtiles");
        create_archive(&path, "png");

        let pool = MbtilesPool::new();
        let first = pool.checkout(&path).expect("checkout");
        assert_eq!(first.format, "png");
        pool.checkin(first);
        assert_eq!(pool.idle_count(&path), 1);

        let second = pool.checkout(&path).expect("checkout again");
        assert_eq!(second.format, "png");
        assert_eq!(pool.idle_count(&path), 0, "idle connection should be reused");
        pool.checkin(second);

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn format_is_normalised_and_sniffed_when_missing() {
        let dir = std::env::temp_dir().join(format!("fyr-mbtiles-format-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create dir");
        let pool = MbtilesPool::new();

        let upper = dir.join("upper.mbtiles");
        create_archive(&upper, " JPEG ");
        assert_eq!(pool.checkout(&upper).expect("checkout").format, "jpg");

        // MBTiles 1.0 style: no format row, PNG tiles.
        let legacy = dir.join("legacy.mbtiles");
        let conn = Connection::open(&legacy).expect("create archive");
        conn.execute_batch(
            "CREATE TABLE metadata (name TEXT, value TEXT);
             CREATE TABLE tiles (zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_data BLOB);",
        )
        .expect("create schema");
        conn.execute(
            "INSERT INTO tiles VALUES (0, 0, 0, ?1)",
            [b"\x89PNG\r\n\x1a\n rest".to_vec()],
        )
        .expect("insert tile");
        drop(conn);
        assert_eq!(pool.checkout(&legacy).expect("checkout").format, "png");

        // No format row and no tiles: vector is the default.
        let empty = dir.join("empty.mbtiles");
        let conn = Connection::open(&empty).expect("create archive");
        conn.execute_batch(
            "CREATE TABLE metadata (name TEXT, value TEXT);
             CREATE TABLE tiles (zoom_level INTEGER, tile_column INTEGER, tile_row INTEGER, tile_data BLOB);",
        )
        .expect("create schema");
        drop(conn);
        assert_eq!(pool.checkout(&empty).expect("checkout").format, "pbf");

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn sniffs_common_tile_formats() {
        assert_eq!(sniff_tile_format(b"\x89PNG\r\n\x1a\n...."), Some("png"));
        assert_eq!(sniff_tile_format(&[0xff, 0xd8, 0xff, 0xe0]), Some("jpg"));
        assert_eq!(sniff_tile_format(b"RIFF\x00\x00\x00\x00WEBPVP8 "), Some("webp"));
        assert_eq!(sniff_tile_format(&[0x1f, 0x8b, 0x08]), Some("pbf"));
        assert_eq!(sniff_tile_format(b"\x1a\x02"), None);
    }

    #[test]
    fn replaced_archive_invalidates_cached_entry() {
        let dir = std::env::temp_dir().join(format!("fyr-mbtiles-pool-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("create dir");
        let path = dir.join("atlas.mbtiles");
        create_archive(&path, "png");

        let pool = MbtilesPool::new();
        let pooled = pool.checkout(&path).expect("checkout");
        pool.checkin(pooled);

        std::fs::remove_file(&path).expect("remove archive");
        create_archive(&path, "pbf");
        // Make sure the fingerprint differs even on coarse-mtime filesystems.
        let conn = Connection::open(&path).expect("reopen");
        conn.execute("INSERT INTO tiles VALUES (0, 0, 0, zeroblob(65536))", [])
            .expect("grow archive");
        drop(conn);

        let pooled = pool.checkout(&path).expect("checkout replaced");
        assert_eq!(pooled.format, "pbf");

        let _ = std::fs::remove_dir_all(dir);
    }
}

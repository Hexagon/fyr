//! Cut a region out of a remote PMTiles world map.
//!
//! The world map is over 100 GB, but a PMTiles archive is indexed: its
//! directories say where each tile is. [`plan`] reads only the directories
//! covering the region and produces the complete header and index of a new,
//! smaller archive plus the list of byte ranges to copy into it. The plan is
//! deterministic, so an interrupted extract continues where it stopped.
//!
//! Format: <https://github.com/protomaps/PMTiles/blob/main/spec/v3/spec.md>.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::time::Duration;

const HEADER_LEN: usize = 127;
/// The header and root directory must fit in the first 16 KiB.
const ROOT_LIMIT: usize = 16_384 - HEADER_LEN;
const MAX_DIRECTORY_BYTES: u64 = 64 * 1024 * 1024;
const MAX_METADATA_BYTES: u64 = 16 * 1024 * 1024;
/// About 20 million tiles; a larger region would not fit in memory on a Pi.
const MAX_ENTRIES: usize = 20_000_000;
const MAX_LEAVES: usize = 50_000;
/// One range request. Small enough to buffer several at once.
const MAX_REQUEST_BYTES: u64 = 4 * 1024 * 1024;
/// Share of unwanted bytes accepted to merge nearby ranges into one request.
const OVERFETCH: f64 = 0.05;
const REQUEST_ATTEMPTS: u32 = 5;
pub const MAX_ZOOM: u8 = 15;

#[derive(Debug, thiserror::Error)]
pub enum ExtractError {
    #[error("{0}")]
    Network(String),
    #[error("server returned HTTP {0}")]
    Http(u16),
    #[error("cannot cut a region out of this map: {0}")]
    Invalid(String),
}

fn invalid(message: impl Into<String>) -> ExtractError {
    ExtractError::Invalid(message.into())
}

/// Tiles `tile_id .. tile_id + run_length` share the bytes at `offset`. In a
/// directory, `run_length == 0` marks a leaf directory instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    tile_id: u64,
    offset: u64,
    length: u32,
    run_length: u32,
}

/// One range request and the parts of its body to keep, in order, as
/// `(position in body, length)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetch {
    pub src: u64,
    pub len: u64,
    pub keep: Vec<(u64, u64)>,
}

impl Fetch {
    pub fn kept(&self) -> u64 {
        self.keep.iter().map(|(_, len)| len).sum()
    }
}

/// A finished index and the tile bytes still to copy after it.
#[derive(Debug)]
pub struct Plan {
    /// Header, directories and metadata of the new archive.
    pub prefix: Vec<u8>,
    pub fetches: Vec<Fetch>,
    /// Size of the finished file.
    pub total: u64,
}

pub fn is_valid_region(bbox: [f64; 4], max_zoom: u8) -> bool {
    let [west, south, east, north] = bbox;
    bbox.iter().all(|v| v.is_finite())
        && (-180.0..=180.0).contains(&west)
        && (-180.0..=180.0).contains(&east)
        && (-90.0..=90.0).contains(&south)
        && (-90.0..=90.0).contains(&north)
        && west < east
        && south < north
        && max_zoom <= MAX_ZOOM
}

// --- Tile ids ---------------------------------------------------------------

/// Id of the first tile at zoom `z`: tiles of all lower zooms come before it.
fn zoom_start(z: u8) -> u64 {
    ((1u64 << (2 * z as u32)) - 1) / 3
}

/// Position of a tile on the Hilbert curve of its zoom level.
fn hilbert(z: u8, mut x: u64, mut y: u64) -> u64 {
    let mut d = 0;
    for bit in (0..z).rev() {
        let s = 1u64 << bit;
        let (rx, ry) = (u64::from(x & s > 0), u64::from(y & s > 0));
        d += s * s * ((3 * rx) ^ ry);
        x &= s - 1;
        y &= s - 1;
        if ry == 0 {
            if rx == 1 {
                x = s - 1 - x;
                y = s - 1 - y;
            }
            std::mem::swap(&mut x, &mut y);
        }
    }
    d
}

fn tile_at(lon: f64, lat: f64, z: u8) -> (u64, u64) {
    let n = (1u64 << z) as f64;
    let lat = lat.clamp(-85.051_128, 85.051_128).to_radians();
    let x = (lon + 180.0) / 360.0 * n;
    let y = (1.0 - lat.tan().asinh() / std::f64::consts::PI) / 2.0 * n;
    let clamp = |v: f64| v.floor().clamp(0.0, n - 1.0) as u64;
    (clamp(x), clamp(y))
}

/// Sorted, disjoint tile id ranges `[start, end)` covering `bbox` at zooms
/// `min_zoom..=max_zoom`.
fn region_ranges(bbox: [f64; 4], min_zoom: u8, max_zoom: u8) -> Vec<(u64, u64)> {
    let [west, south, east, north] = bbox;
    let mut ranges = Vec::new();
    for z in min_zoom..=max_zoom {
        let (x0, y0) = tile_at(west, north, z);
        let (x1, y1) = tile_at(east, south, z);
        cover(z, (x0, y0, x1, y1), (0, 0, 0), &mut ranges);
    }
    ranges.sort_unstable();
    let mut merged: Vec<(u64, u64)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        match merged.last_mut() {
            Some(last) if last.1 == start => last.1 = end,
            _ => merged.push((start, end)),
        }
    }
    merged
}

/// Descend from the quadtree node `(level, x, y)`. All zoom-`z` tiles below a
/// node are consecutive on the Hilbert curve, so a node inside the box is one
/// range.
fn cover(z: u8, area: (u64, u64, u64, u64), node: (u8, u64, u64), out: &mut Vec<(u64, u64)>) {
    let (x0, y0, x1, y1) = area;
    let (level, x, y) = node;
    let shift = z - level;
    let (left, top) = (x << shift, y << shift);
    let (right, bottom) = (left + (1 << shift) - 1, top + (1 << shift) - 1);
    if left > x1 || right < x0 || top > y1 || bottom < y0 {
        return;
    }
    if left >= x0 && right <= x1 && top >= y0 && bottom <= y1 {
        let count = 1u64 << (2 * shift as u32);
        let start = zoom_start(z) + hilbert(level, x, y) * count;
        out.push((start, start + count));
        return;
    }
    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        cover(z, area, (level + 1, 2 * x + dx, 2 * y + dy), out);
    }
}

// --- Directories ------------------------------------------------------------

fn read_varint(bytes: &mut &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = bytes.split_first()?;
        *bytes = rest;
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(value);
        }
    }
    None
}

fn write_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

const GZIP: u8 = 2;

fn decompress(bytes: &[u8], compression: u8) -> Result<Vec<u8>, ExtractError> {
    match compression {
        1 => Ok(bytes.to_vec()),
        GZIP => {
            let mut out = Vec::new();
            flate2::read::GzDecoder::new(bytes)
                .take(MAX_DIRECTORY_BYTES + 1)
                .read_to_end(&mut out)
                .map_err(|error| invalid(format!("damaged directory ({error})")))?;
            if out.len() as u64 > MAX_DIRECTORY_BYTES {
                return Err(invalid("directory too large"));
            }
            Ok(out)
        }
        _ => Err(invalid("unsupported directory compression")),
    }
}

fn compress(bytes: Vec<u8>, compression: u8) -> Vec<u8> {
    if compression != GZIP {
        return bytes;
    }
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    // Writing to a Vec cannot fail.
    let _ = encoder.write_all(&bytes);
    encoder.finish().unwrap_or_default()
}

fn parse_directory(bytes: &[u8], compression: u8) -> Result<Vec<Entry>, ExtractError> {
    let raw = decompress(bytes, compression)?;
    parse_entries(&raw).ok_or_else(|| invalid("damaged directory"))
}

fn parse_entries(mut raw: &[u8]) -> Option<Vec<Entry>> {
    let input = &mut raw;
    let count = usize::try_from(read_varint(input)?).ok()?;
    // Every entry takes at least four bytes.
    if count > input.len() / 4 + 1 {
        return None;
    }
    let mut entries = vec![Entry { tile_id: 0, offset: 0, length: 0, run_length: 0 }; count];
    let mut id = 0u64;
    for entry in &mut entries {
        id = id.checked_add(read_varint(input)?)?;
        entry.tile_id = id;
    }
    for entry in &mut entries {
        entry.run_length = read_varint(input)?.try_into().ok()?;
    }
    for entry in &mut entries {
        entry.length = read_varint(input)?.try_into().ok()?;
    }
    for i in 0..count {
        let value = read_varint(input)?;
        entries[i].offset = if value == 0 && i > 0 {
            entries[i - 1].offset.checked_add(u64::from(entries[i - 1].length))?
        } else {
            value.checked_sub(1)?
        };
    }
    Some(entries)
}

fn serialize_directory(entries: &[Entry], compression: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(entries.len() * 6);
    write_varint(&mut out, entries.len() as u64);
    let mut last = 0;
    for entry in entries {
        write_varint(&mut out, entry.tile_id - last);
        last = entry.tile_id;
    }
    for entry in entries {
        write_varint(&mut out, u64::from(entry.run_length));
    }
    for entry in entries {
        write_varint(&mut out, u64::from(entry.length));
    }
    let mut next = None;
    for entry in entries {
        write_varint(&mut out, if next == Some(entry.offset) { 0 } else { entry.offset + 1 });
        next = Some(entry.offset + u64::from(entry.length));
    }
    compress(out, compression)
}

/// Root directory and leaf directories for `entries`; the root is kept
/// within [`ROOT_LIMIT`] by using larger leaves when needed.
fn build_directories(entries: &[Entry], compression: u8) -> (Vec<u8>, Vec<u8>) {
    if entries.len() < 16_384 {
        let root = serialize_directory(entries, compression);
        if root.len() <= ROOT_LIMIT {
            return (root, Vec::new());
        }
    }
    let mut leaf_size = 4096.max(entries.len() / 3500);
    loop {
        let mut leaves = Vec::new();
        let mut root = Vec::new();
        for chunk in entries.chunks(leaf_size) {
            let leaf = serialize_directory(chunk, compression);
            root.push(Entry {
                tile_id: chunk[0].tile_id,
                offset: leaves.len() as u64,
                length: leaf.len() as u32,
                run_length: 0,
            });
            leaves.extend_from_slice(&leaf);
        }
        let root = serialize_directory(&root, compression);
        if root.len() <= ROOT_LIMIT {
            return (root, leaves);
        }
        leaf_size *= 2;
    }
}

/// Split a directory into tile entries inside `ranges` (trimmed to them) and
/// leaf directories that may contain some.
fn select(directory: &[Entry], ranges: &[(u64, u64)], tiles: &mut Vec<Entry>, leaves: &mut Vec<Entry>) {
    for (i, entry) in directory.iter().enumerate() {
        let end = if entry.run_length == 0 {
            directory.get(i + 1).map_or(u64::MAX, |next| next.tile_id)
        } else {
            entry.tile_id.saturating_add(u64::from(entry.run_length))
        };
        let first = ranges.partition_point(|range| range.1 <= entry.tile_id);
        let mut inside = ranges[first..].iter().take_while(|range| range.0 < end);
        if entry.run_length == 0 {
            if inside.next().is_some() {
                leaves.push(*entry);
            }
            continue;
        }
        for range in inside {
            let start = entry.tile_id.max(range.0);
            tiles.push(Entry { tile_id: start, run_length: (end.min(range.1) - start) as u32, ..*entry });
        }
    }
}

/// Give the tiles consecutive offsets in the new archive. Returns the source
/// ranges to copy, in output order, and the number of distinct tiles.
fn renumber(tiles: &mut [Entry]) -> (Vec<(u64, u64)>, u64) {
    let mut placed: HashMap<u64, u64> = HashMap::with_capacity(tiles.len());
    let mut ranges: Vec<(u64, u64)> = Vec::new();
    let mut next = 0;
    for tile in tiles {
        let (source, length) = (tile.offset, u64::from(tile.length));
        tile.offset = *placed.entry(source).or_insert_with(|| {
            match ranges.last_mut() {
                Some(last) if last.0 + last.1 == source => last.1 += length,
                _ => ranges.push((source, length)),
            }
            next += length;
            next - length
        });
    }
    (ranges, placed.len() as u64)
}

/// Turn source ranges into requests: small gaps are fetched and thrown away
/// (at most [`OVERFETCH`] of the total), long ranges are split.
fn build_fetches(ranges: &[(u64, u64)], base: u64) -> Vec<Fetch> {
    let gap = |a: &(u64, u64), b: &(u64, u64)| b.0.checked_sub(a.0 + a.1);
    let wanted: u64 = ranges.iter().map(|range| range.1).sum();
    let mut gaps: Vec<u64> = ranges.windows(2).filter_map(|pair| gap(&pair[0], &pair[1])).collect();
    gaps.sort_unstable();
    let mut budget = (wanted as f64 * OVERFETCH) as u64;
    let mut largest = 0;
    for value in gaps {
        if value > budget {
            break;
        }
        budget -= value;
        largest = value;
    }

    let mut fetches: Vec<Fetch> = Vec::new();
    for &(start, length) in ranges {
        let (mut src, mut left) = (base + start, length);
        while left > 0 {
            if let Some(last) = fetches.last_mut() {
                let end = last.src + last.len;
                if src >= end && src - end <= largest && (src - last.src) < MAX_REQUEST_BYTES {
                    let take = left.min(MAX_REQUEST_BYTES - (src - last.src));
                    let position = src - last.src;
                    match last.keep.last_mut() {
                        Some(part) if part.0 + part.1 == position => part.1 += take,
                        _ => last.keep.push((position, take)),
                    }
                    last.len = position + take;
                    src += take;
                    left -= take;
                    continue;
                }
            }
            let take = left.min(MAX_REQUEST_BYTES);
            fetches.push(Fetch { src, len: take, keep: vec![(0, take)] });
            src += take;
            left -= take;
        }
    }
    fetches
}

// --- Remote access ----------------------------------------------------------

/// Fetch exactly `len` bytes at `offset`, retrying temporary failures.
pub async fn fetch_range(client: &reqwest::Client, url: &str, offset: u64, len: u64) -> Result<Vec<u8>, ExtractError> {
    let mut attempt = 1;
    loop {
        let error = match try_range(client, url, offset, len).await {
            Ok(bytes) => return Ok(bytes),
            Err(error) => error,
        };
        let temporary = match &error {
            ExtractError::Network(_) => true,
            ExtractError::Http(status) => matches!(status, 408 | 429) || *status >= 500,
            ExtractError::Invalid(_) => false,
        };
        if !temporary || attempt >= REQUEST_ATTEMPTS {
            return Err(error);
        }
        tokio::time::sleep(Duration::from_millis(500 * 2u64.pow(attempt - 1))).await;
        attempt += 1;
    }
}

async fn try_range(client: &reqwest::Client, url: &str, offset: u64, len: u64) -> Result<Vec<u8>, ExtractError> {
    if len == 0 {
        return Ok(Vec::new());
    }
    let network = |error: reqwest::Error| ExtractError::Network(format!("request failed: {error}"));
    let range = format!("bytes={}-{}", offset, offset + len - 1);
    let mut response = client.get(url).header(reqwest::header::RANGE, range).send().await.map_err(network)?;
    let status = response.status();
    if status == reqwest::StatusCode::OK {
        // Never read this body: it is the whole world.
        return Err(invalid("the server does not support partial downloads"));
    }
    if status != reqwest::StatusCode::PARTIAL_CONTENT {
        return Err(ExtractError::Http(status.as_u16()));
    }
    let mut body = Vec::with_capacity(len as usize);
    while let Some(chunk) = response.chunk().await.map_err(network)? {
        if (body.len() + chunk.len()) as u64 > len {
            return Err(ExtractError::Network("server sent more data than requested".into()));
        }
        body.extend_from_slice(&chunk);
    }
    if body.len() as u64 != len {
        return Err(ExtractError::Network("connection closed early".into()));
    }
    Ok(body)
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    let mut value = [0; 8];
    value.copy_from_slice(&bytes[at..at + 8]);
    u64::from_le_bytes(value)
}

/// Read the world map's index and lay out the region's archive.
pub async fn plan(client: &reqwest::Client, url: &str, bbox: [f64; 4], max_zoom: u8) -> Result<Plan, ExtractError> {
    let mut header = fetch_range(client, url, 0, HEADER_LEN as u64).await?;
    if &header[..8] != b"PMTiles\x03" {
        return Err(invalid("not a PMTiles version 3 archive"));
    }
    if header[96] != 1 {
        return Err(invalid("the archive is not clustered"));
    }
    let compression = header[97];
    let (root_offset, root_length) = (u64_at(&header, 8), u64_at(&header, 16));
    let (metadata_offset, metadata_length) = (u64_at(&header, 24), u64_at(&header, 32));
    let leaf_offset = u64_at(&header, 40);
    let tile_offset = u64_at(&header, 56);
    if root_length > MAX_DIRECTORY_BYTES || metadata_length > MAX_METADATA_BYTES {
        return Err(invalid("the index is too large"));
    }
    let min_zoom = header[100];
    let max_zoom = max_zoom.min(header[101]).min(MAX_ZOOM);
    if min_zoom > max_zoom {
        return Err(invalid("the archive has no tiles at these zoom levels"));
    }

    let ranges = region_ranges(bbox, min_zoom, max_zoom);
    let root = fetch_range(client, url, root_offset, root_length).await?;
    let (mut tiles, mut leaves) = (Vec::new(), Vec::new());
    select(&parse_directory(&root, compression)?, &ranges, &mut tiles, &mut leaves);

    // The spec allows leaves below leaves; real archives have one level.
    let mut leaf_count = 0;
    while !leaves.is_empty() {
        leaf_count += leaves.len();
        if leaf_count > MAX_LEAVES || leaves.iter().any(|leaf| u64::from(leaf.length) > MAX_DIRECTORY_BYTES) {
            return Err(invalid("the index is too large"));
        }
        let wanted: Vec<(u64, u64)> = leaves.iter().map(|leaf| (leaf.offset, u64::from(leaf.length))).collect();
        let mut stream = download(client.clone(), url.to_string(), build_fetches(&wanted, leaf_offset));
        // Leaves come back as one byte stream; cut it up again by length.
        let mut buffer: Vec<u8> = Vec::new();
        let mut pending = leaves.iter();
        let mut below = Vec::new();
        let mut current = pending.next();
        while let Some(part) = futures::StreamExt::next(&mut stream).await {
            buffer.extend_from_slice(&part?);
            let mut used = 0;
            while let Some(leaf) = current {
                let end = used + leaf.length as usize;
                if end > buffer.len() {
                    break;
                }
                select(&parse_directory(&buffer[used..end], compression)?, &ranges, &mut tiles, &mut below);
                used = end;
                current = pending.next();
            }
            buffer.drain(..used);
            if tiles.len() > MAX_ENTRIES {
                return Err(invalid("the region is too large; choose a smaller area or fewer zoom levels"));
            }
        }
        leaves = below;
    }
    if tiles.is_empty() {
        return Err(invalid("the archive has no tiles in this region"));
    }
    tiles.sort_unstable_by_key(|tile| tile.tile_id);

    let addressed: u64 = tiles.iter().map(|tile| u64::from(tile.run_length)).sum();
    let (source_ranges, contents) = renumber(&mut tiles);
    let tile_bytes: u64 = source_ranges.iter().map(|range| range.1).sum();
    let metadata = fetch_range(client, url, metadata_offset, metadata_length).await?;
    let (root, leaf_directories) = build_directories(&tiles, compression);

    let metadata_at = (HEADER_LEN + root.len()) as u64;
    let leaves_at = metadata_at + metadata.len() as u64;
    let tiles_at = leaves_at + leaf_directories.len() as u64;
    for (at, value) in [
        (8, HEADER_LEN as u64),
        (16, root.len() as u64),
        (24, metadata_at),
        (32, metadata.len() as u64),
        (40, leaves_at),
        (48, leaf_directories.len() as u64),
        (56, tiles_at),
        (64, tile_bytes),
        (72, addressed),
        (80, tiles.len() as u64),
        (88, contents),
    ] {
        header[at..at + 8].copy_from_slice(&value.to_le_bytes());
    }
    header[101] = max_zoom;
    let [west, south, east, north] = bbox;
    let mut put = |at: usize, degrees: f64| {
        header[at..at + 4].copy_from_slice(&((degrees * 1e7) as i32).to_le_bytes());
    };
    put(102, west);
    put(106, south);
    put(110, east);
    put(114, north);
    put(119, (west + east) / 2.0);
    put(123, (south + north) / 2.0);
    header[118] = header[118].clamp(min_zoom, max_zoom);

    let mut prefix = header;
    prefix.extend_from_slice(&root);
    prefix.extend_from_slice(&metadata);
    prefix.extend_from_slice(&leaf_directories);
    Ok(Plan { total: prefix.len() as u64 + tile_bytes, prefix, fetches: build_fetches(&source_ranges, tile_offset) })
}

/// Run the requests a few at a time and yield the wanted bytes of each, in order.
pub fn download(
    client: reqwest::Client,
    url: String,
    fetches: Vec<Fetch>,
) -> futures::stream::BoxStream<'static, Result<Vec<u8>, ExtractError>> {
    use futures::StreamExt;
    const PARALLEL_REQUESTS: usize = 6;
    futures::stream::iter(fetches)
        .map(move |fetch| {
            let (client, url) = (client.clone(), url.clone());
            async move {
                let body = fetch_range(&client, &url, fetch.src, fetch.len).await?;
                if fetch.keep.len() == 1 && fetch.kept() == fetch.len {
                    return Ok(body);
                }
                let mut wanted = Vec::with_capacity(fetch.kept() as usize);
                for (at, len) in &fetch.keep {
                    wanted.extend_from_slice(&body[*at as usize..(at + len) as usize]);
                }
                Ok(wanted)
            }
        })
        .buffered(PARALLEL_REQUESTS)
        .boxed()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::test_server::TestServer;

    /// Clustered archive with every tile of zooms `0..=max_zoom`. Tiles hold
    /// their own id, except that ids divisible by 5 share one "sea" tile.
    pub(crate) fn world(max_zoom: u8) -> Vec<u8> {
        let mut data: Vec<u8> = Vec::new();
        let mut entries: Vec<Entry> = Vec::new();
        let mut sea = None;
        for id in 0..zoom_start(max_zoom + 1) {
            let offset = if id % 5 == 0 && sea.is_some() {
                sea.unwrap_or(0)
            } else {
                data.len() as u64
            };
            if offset == data.len() as u64 {
                let tile = if id % 5 == 0 { "sea".repeat(4) } else { format!("tile {id:>7}") };
                assert_eq!(tile.len(), 12);
                data.extend_from_slice(tile.as_bytes());
            }
            if id % 5 == 0 {
                sea = Some(offset);
            }
            entries.push(Entry { tile_id: id, offset, length: 12, run_length: 1 });
        }
        let metadata = compress(br#"{"attribution":"OSM"}"#.to_vec(), GZIP);
        // Small leaves, so that extracts read several of them.
        let (mut root, mut leaves) = (Vec::new(), Vec::new());
        for chunk in entries.chunks(300) {
            let leaf = serialize_directory(chunk, GZIP);
            root.push(Entry {
                tile_id: chunk[0].tile_id,
                offset: leaves.len() as u64,
                length: leaf.len() as u32,
                run_length: 0,
            });
            leaves.extend_from_slice(&leaf);
        }
        let root = serialize_directory(&root, GZIP);
        let mut out = b"PMTiles\x03".to_vec();
        out.resize(HEADER_LEN, 0);
        let metadata_at = HEADER_LEN + root.len();
        let leaves_at = metadata_at + metadata.len();
        let values = [HEADER_LEN, root.len(), metadata_at, metadata.len(), leaves_at, leaves.len(), leaves_at + leaves.len(), data.len()];
        for (i, value) in values.into_iter().enumerate() {
            out[8 + i * 8..16 + i * 8].copy_from_slice(&(value as u64).to_le_bytes());
        }
        out[96] = 1;
        out[97] = GZIP;
        out[98] = GZIP;
        out[99] = 1;
        out[101] = max_zoom;
        for part in [root, metadata, leaves, data] {
            out.extend_from_slice(&part);
        }
        out
    }

    /// Independent lookup of one tile in a finished archive.
    pub(crate) fn tile(archive: &[u8], id: u64) -> Option<Vec<u8>> {
        let mut directory = parse_directory(&archive[127..127 + u64_at(archive, 16) as usize], archive[97]).unwrap();
        loop {
            let entry = *directory.iter().rev().find(|entry| entry.tile_id <= id)?;
            if entry.run_length > 0 {
                let at = (u64_at(archive, 56) + entry.offset) as usize;
                return (id < entry.tile_id + u64::from(entry.run_length))
                    .then(|| archive[at..at + entry.length as usize].to_vec());
            }
            let at = (u64_at(archive, 40) + entry.offset) as usize;
            directory = parse_directory(&archive[at..at + entry.length as usize], archive[97]).unwrap();
        }
    }

    fn client() -> reqwest::Client {
        reqwest::Client::builder().no_proxy().build().unwrap()
    }

    const SWEDEN: [f64; 4] = [10.5, 55.2, 24.2, 69.1];

    #[test]
    fn tile_ids_match_the_specification() {
        // Examples from the PMTiles v3 specification.
        for ((z, x, y), id) in [
            ((0, 0, 0), 0),
            ((1, 0, 0), 1),
            ((1, 0, 1), 2),
            ((1, 1, 1), 3),
            ((1, 1, 0), 4),
            ((2, 0, 0), 5),
            ((12, 3423, 1763), 19_078_479),
        ] {
            assert_eq!(zoom_start(z) + hilbert(z, x, y), id, "{z}/{x}/{y}");
        }
    }

    #[test]
    fn region_ranges_cover_exactly_the_box() {
        for z in 0..=7u8 {
            let ranges = region_ranges(SWEDEN, z, z);
            let (x0, y0) = tile_at(SWEDEN[0], SWEDEN[3], z);
            let (x1, y1) = tile_at(SWEDEN[2], SWEDEN[1], z);
            for x in 0..1u64 << z {
                for y in 0..1u64 << z {
                    let id = zoom_start(z) + hilbert(z, x, y);
                    let inside = (x0..=x1).contains(&x) && (y0..=y1).contains(&y);
                    assert_eq!(ranges.iter().any(|r| (r.0..r.1).contains(&id)), inside, "{z}/{x}/{y}");
                }
            }
        }
    }

    #[test]
    fn directories_round_trip_and_split_into_leaves() {
        let entries: Vec<Entry> = (0..200_000u64)
            .map(|i| Entry { tile_id: i * 3, offset: i * 7919 % 1_000_003, length: 10 + (i % 90) as u32, run_length: 1 })
            .collect();
        let (root, leaves) = build_directories(&entries, GZIP);
        assert!(root.len() <= ROOT_LIMIT && !leaves.is_empty());
        let mut all = Vec::new();
        for leaf in parse_directory(&root, GZIP).unwrap() {
            let at = leaf.offset as usize;
            all.extend(parse_directory(&leaves[at..at + leaf.length as usize], GZIP).unwrap());
        }
        assert_eq!(all, entries);
        assert!(parse_entries(&[0xff, 0xff, 0xff, 0xff, 0x0f]).is_none());
    }

    #[test]
    fn runs_are_trimmed_to_the_region() {
        let run = Entry { tile_id: 10, offset: 0, length: 5, run_length: 20 };
        let (mut tiles, mut leaves) = (Vec::new(), Vec::new());
        select(&[run], &[(0, 12), (15, 17), (29, 40)], &mut tiles, &mut leaves);
        let runs: Vec<(u64, u32)> = tiles.iter().map(|t| (t.tile_id, t.run_length)).collect();
        assert_eq!(runs, [(10, 2), (15, 2), (29, 1)]);
    }

    #[test]
    fn requests_merge_small_gaps_and_split_long_ranges() {
        let big = MAX_REQUEST_BYTES * 2 + 5;
        let ranges = [(0, 1000), (1010, 1000), (900_000_000, big)];
        let fetches = build_fetches(&ranges, 100);
        assert_eq!(fetches[0], Fetch { src: 100, len: 2010, keep: vec![(0, 1000), (1010, 1000)] });
        assert_eq!(fetches.len(), 4);
        assert!(fetches.iter().all(|fetch| fetch.len <= MAX_REQUEST_BYTES));
        assert_eq!(fetches.iter().map(Fetch::kept).sum::<u64>(), 2000 + big);
    }

    #[tokio::test]
    async fn extracted_archive_has_the_region_and_nothing_else() {
        let source = world(7);
        let server = TestServer::start(source.clone(), None, true).await;
        let url = server.url("/20261222.pmtiles");
        let plan = plan(&client(), &url, SWEDEN, 6).await.unwrap();

        let mut archive = plan.prefix.clone();
        let mut stream = download(client(), url, plan.fetches);
        while let Some(part) = futures::StreamExt::next(&mut stream).await {
            archive.extend(part.unwrap());
        }
        assert_eq!(archive.len() as u64, plan.total);
        assert!(archive.len() < source.len() / 4);

        let ranges = region_ranges(SWEDEN, 0, 6);
        for id in 0..zoom_start(8) {
            let wanted = ranges.iter().any(|r| (r.0..r.1).contains(&id));
            assert_eq!(tile(&archive, id), wanted.then(|| tile(&source, id).unwrap()), "tile {id}");
        }
        assert_eq!(archive[101], 6);
        assert_eq!(i32::from_le_bytes(archive[102..106].try_into().unwrap()), 105_000_000);
        let metadata = u64_at(&archive, 24) as usize;
        let metadata = decompress(&archive[metadata..metadata + u64_at(&archive, 32) as usize], GZIP).unwrap();
        assert_eq!(metadata, br#"{"attribution":"OSM"}"#);
    }

    #[tokio::test]
    async fn refuses_servers_without_range_support_and_other_files() {
        let server = TestServer::start(world(3), None, false).await;
        let error = plan(&client(), &server.url("/a.pmtiles"), SWEDEN, 3).await.unwrap_err();
        assert!(matches!(error, ExtractError::Invalid(_)), "{error}");
        let server = TestServer::start(vec![7; 5000], None, true).await;
        let error = plan(&client(), &server.url("/a.pmtiles"), SWEDEN, 3).await.unwrap_err();
        assert!(error.to_string().contains("not a PMTiles"), "{error}");
        let error = plan(&client(), &server.url("/missing"), SWEDEN, 3).await.unwrap_err();
        assert!(matches!(error, ExtractError::Http(404)), "{error}");
    }

    #[test]
    fn region_validation() {
        assert!(is_valid_region(SWEDEN, 14));
        assert!(!is_valid_region([24.0, 55.0, 10.0, 69.0], 14));
        assert!(!is_valid_region([f64::NAN, 55.0, 10.0, 69.0], 14));
        assert!(!is_valid_region(SWEDEN, 16));
    }
}

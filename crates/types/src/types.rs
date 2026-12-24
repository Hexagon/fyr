//! Core types and data structures for Fyr

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Content types supported by Fyr
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContentType {
    /// Map tiles in PMTiles format
    Map,
    /// Books in EPUB, MOBI, PDF, Markdown, or ZIM format
    Book,
    /// Point of Interest data in FlatGeoBuf or GeoJSON format
    Poi,
    /// Local GGUF model files for the offline assistant
    Model,
    /// Generic files that do not belong to a specialized category
    Misc,
}

impl ContentType {
    pub fn directory_name(&self) -> &'static str {
        match self {
            ContentType::Map => "maps",
            ContentType::Book => "books",
            ContentType::Poi => "poi",
            ContentType::Model => "models",
            ContentType::Misc => "misc",
        }
    }

    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_lowercase().as_str() {
            "pmtiles" | "mbtiles" => Some(ContentType::Map),
            "epub" | "pdf" | "mobi" | "md" | "zim" => Some(ContentType::Book),
            "fgb" | "geojson" | "json" => Some(ContentType::Poi),
            "gguf" => Some(ContentType::Model),
            "txt" | "csv" | "zip" | "7z" | "log" | "exe" | "msi" | "msp" | "dmg" | "pkg" | "deb" | "rpm" | "appimage" | "apk" => Some(ContentType::Misc),
            _ => None,
        }
    }
}

/// Metadata for a downloadable content item
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentMetadata {
    pub id: String,
    pub name: String,
    /// Human-readable title extracted from the file's internal metadata, if available.
    /// For EPUB files this is the `dc:title` from the OPF package document.
    /// For ZIM archives this is the `Title` metadata entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub content_type: ContentType,
    pub file_path: PathBuf,
    pub file_size: u64,
    pub checksum: Option<String>,
    pub created_at: String,
}

/// Unified book metadata returned by the library API.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookMetadata {
    pub filename: String,
    pub format: String,
    pub title: Option<String>,
    pub author: Option<String>,
    pub file_size: u64,
    pub mime_type: String,
    pub toc_available: bool,
    pub search_available: bool,
}

/// A single entry in a book's table of contents.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TocEntry {
    pub id: String,
    pub title: String,
    pub depth: u32,
}

/// A single search result within a book.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    pub path: String,
    pub title: String,
    pub snippet: Option<String>,
}

/// Response wrapper for book search.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookSearchResponse {
    pub filename: String,
    pub query: String,
    pub results: Vec<SearchResult>,
}

/// Status of a download task
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    Queued,
    Downloading,
    Validating,
    /// Streaming the finished file through SHA-256 to compare it with the
    /// checksum supplied when the task was created.
    Verifying,
    Routing,
    Completed,
    Failed,
    Cancelled,
}

/// Download task representing a content ingestion job
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DownloadTask {
    pub id: String,
    pub source: DownloadSource,
    pub status: DownloadStatus,
    pub progress: f32,
    pub bytes_downloaded: u64,
    pub total_bytes: Option<u64>,
    pub error: Option<String>,
    pub content_type: Option<ContentType>,
    pub created_at: String,
    pub updated_at: String,
    /// Expected SHA-256 (lowercase hex) of the finished file, if supplied.
    #[serde(default)]
    pub sha256: Option<String>,
    /// Strong `ETag` of the remote file from the response that started the
    /// partial file; sent as `If-Range` when resuming.
    #[serde(default)]
    pub etag: Option<String>,
    /// `Last-Modified` of the remote file, used as the `If-Range` validator
    /// when no strong ETag is available.
    #[serde(default)]
    pub last_modified: Option<String>,
    /// True when a failed URL task kept its partial file and can be resumed
    /// with `POST /api/download/:task_id/retry`.
    #[serde(default)]
    pub resumable: bool,
    /// Byte offset the current (or last) transfer resumed from via an HTTP
    /// `Range` request; `None` when the transfer started from byte zero.
    #[serde(default)]
    pub resumed_from: Option<u64>,
    /// Machine-readable reason for a failure, so clients can translate it.
    /// `error` always holds the technical message.
    #[serde(default)]
    pub error_code: Option<DownloadErrorCode>,
    /// HTTP status behind an [`DownloadErrorCode::Http`] failure.
    #[serde(default)]
    pub http_status: Option<u16>,
    /// File name announced by the server (`Content-Disposition` or the
    /// address after redirects) when the URL itself has no usable one.
    #[serde(default)]
    pub filename: Option<String>,
}

/// Why a download task failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadErrorCode {
    /// The server could not be reached or the connection kept breaking.
    Network,
    /// The server answered with an HTTP error (see `http_status`).
    Http,
    /// The address leads to a web page instead of a file.
    WebPage,
    /// The file type is not one Fyr has a folder for.
    UnsupportedType,
    /// The finished file does not match the expected SHA-256.
    Checksum,
    /// Writing, moving or reading the file on this device failed.
    Storage,
    /// Fyr stopped while the download was running.
    Interrupted,
}

/// Source of content being downloaded
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum DownloadSource {
    Url { url: String },
    LocalFile { path: PathBuf },
    /// A region cut out of a remote PMTiles world map with HTTP range
    /// requests. `bbox` is `[west, south, east, north]` in degrees.
    MapExtract { url: String, name: String, bbox: [f64; 4], max_zoom: u8 },
}

/// Server configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub data_dir: PathBuf,
}

/// Validation result for content
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationResult {
    pub valid: bool,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
    pub detected_type: Option<ContentType>,
}

impl Default for ValidationResult {
    fn default() -> Self {
        Self {
            valid: true,
            warnings: Vec::new(),
            errors: Vec::new(),
            detected_type: None,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::ContentType;

    #[test]
    fn content_type_directory_names_match_expected() {
        assert_eq!(ContentType::Map.directory_name(), "maps");
        assert_eq!(ContentType::Book.directory_name(), "books");
        assert_eq!(ContentType::Poi.directory_name(), "poi");
        assert_eq!(ContentType::Model.directory_name(), "models");
        assert_eq!(ContentType::Misc.directory_name(), "misc");
    }

    #[test]
    fn content_type_from_extension_maps_supported_values() {
        assert_eq!(
            ContentType::from_extension("pmtiles"),
            Some(ContentType::Map)
        );
        assert_eq!(
            ContentType::from_extension("MBTILES"),
            Some(ContentType::Map)
        );
        assert_eq!(ContentType::from_extension("epub"), Some(ContentType::Book));
        assert_eq!(ContentType::from_extension("PDF"), Some(ContentType::Book));
        assert_eq!(ContentType::from_extension("fgb"), Some(ContentType::Poi));
        assert_eq!(
            ContentType::from_extension("GEOJSON"),
            Some(ContentType::Poi)
        );
        assert_eq!(
            ContentType::from_extension("gguf"),
            Some(ContentType::Model)
        );
        assert_eq!(ContentType::from_extension("csv"), Some(ContentType::Misc));
        assert_eq!(ContentType::from_extension("unknown"), None);
    }
}

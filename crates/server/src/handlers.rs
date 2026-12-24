//! API request/response handlers

use crate::ai::types::{
    ImportModelRequest, ImportModelResponse, InferStreamBody, InferStreamQuery, LoadModelResponse,
    ModelHealthResponse, UploadModelResponse,
};
use crate::AppState;
use axum::{
    body::Body,
    extract::{Multipart, Path, Query, State},
    http::{header, HeaderValue, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        Html, IntoResponse, Response,
    },
    Json,
};
use downloader::{
    DEFAULT_REQUEST_TIMEOUT_SECS, MAX_REQUEST_TIMEOUT_SECS, MIN_REQUEST_TIMEOUT_SECS,
};
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use std::panic::AssertUnwindSafe;
use std::path::Path as FsPath;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::StreamExt;
use tower::ServiceExt;
use tracing::{error, warn};
use types::{AppSettings, ContentMetadata, ContentType, DownloadSource, GeoPosition};
use uuid::Uuid;
use walkdir::WalkDir;
use zim::{DirectoryEntry, MimeType, Namespace, Zim};

const DEFAULT_ASSISTANT_TEMPERATURE: f64 = 0.2;
const DEFAULT_ASSISTANT_MAX_TOKENS: usize = 512;
const DEFAULT_ASSISTANT_NUM_CTX: usize = 2048;
const HIGH_RAM_ASSISTANT_NUM_CTX: usize = 8192;
const HIGH_RAM_THRESHOLD_KIB: u64 = 16 * 1024 * 1024;

#[derive(Serialize)]
pub struct StatusResponse {
    pub version: String,
    pub status: String,
    pub data_dir: String,
    pub content_count: ContentCountResponse,
    pub tls: TlsStatusResponse,
}

/// Built-in HTTPS state, part of `GET /api/status`.
#[derive(Serialize)]
pub struct TlsStatusResponse {
    pub enabled: bool,
    /// `off`, `self-signed` or `provided`.
    pub mode: &'static str,
    /// SHA-256 certificate fingerprint (`AB:CD:...`). Only for callers who
    /// may view system details (`auth::can_view_system_details`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fingerprint_sha256: Option<String>,
}

#[derive(Serialize)]
pub struct ContentCountResponse {
    pub maps: usize,
    pub books: usize,
    pub poi: usize,
    pub models: usize,
    pub misc: usize,
}

#[derive(Serialize)]
pub struct StorageResponse {
    pub data_dir: String,
    pub total_bytes: u64,
    pub total_human: String,
    pub free_bytes: Option<u64>,
    pub free_human: Option<String>,
    pub capacity_bytes: Option<u64>,
    pub capacity_human: Option<String>,
    pub by_category: std::collections::HashMap<String, StorageCategoryInfo>,
}

#[derive(Serialize)]
pub struct StorageCategoryInfo {
    pub bytes: u64,
    pub human: String,
    pub files: usize,
}

#[derive(Serialize)]
pub struct ConfigResponse {
    pub data_dir: String,
    pub server_host: String,
    pub server_port: u16,
    pub directories: DirectoriesResponse,
}

#[derive(Deserialize)]
pub struct UpdateSettingsRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Option<GeoPosition>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modules: Option<std::collections::HashMap<String, serde_json::Value>>,
}

#[derive(Serialize)]
pub struct DirectoriesResponse {
    pub maps: String,
    pub books: String,
    pub poi: String,
    pub inbox: String,
    pub models: String,
    pub misc: String,
}

#[derive(Deserialize)]
pub struct CreateDownloadRequest {
    pub url: String,
    /// Optional expected SHA-256 (64 hex characters) verified before routing.
    #[serde(default)]
    pub sha256: Option<String>,
}

#[derive(Serialize)]
pub struct CreateDownloadResponse {
    pub task_id: String,
}

#[derive(Serialize)]
pub struct UploadFileResponse {
    pub filename: String,
    pub stored_in: String,
    pub size_bytes: u64,
    pub detected_type: Option<ContentType>,
}

#[derive(Serialize)]
pub struct ErrorMessageResponse {
    pub message: String,
}

#[derive(Serialize)]
pub struct ReaderFormatCapabilities {
    pub format: String,
    pub supported: bool,
    pub supports_search: bool,
    pub supports_navigation: bool,
    pub supports_inline_render: bool,
}

#[derive(Serialize)]
pub struct ReaderCapabilitiesResponse {
    pub module: String,
    pub version: String,
    pub formats: Vec<ReaderFormatCapabilities>,
}

#[derive(Serialize)]
pub struct ZimArchiveMetaResponse {
    pub filename: String,
    pub size_bytes: u64,
    pub content_url: String,
    pub source_path: String,
}

#[derive(Serialize)]
pub struct ZimReaderCapabilitiesResponse {
    pub filename: String,
    pub mode: String,
    pub supports_native_render: bool,
    pub supports_search: bool,
    pub archive_url: String,
}

#[derive(Deserialize)]
pub struct ZimNativeArticleQuery {
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Deserialize)]
pub struct ZimNativeSearchQuery {
    pub q: String,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Serialize)]
pub struct ZimNativeSearchItem {
    pub path: String,
    pub title: String,
}

#[derive(Serialize)]
pub struct ZimNativeSearchResponse {
    pub filename: String,
    pub query: String,
    pub results: Vec<ZimNativeSearchItem>,
}

#[derive(Serialize)]
pub struct ZimNativeArticleResponse {
    pub filename: String,
    pub path: String,
    pub title: String,
    pub mime_type: String,
    pub content: String,
}

#[derive(Serialize)]
pub struct ReaderOpenResponse {
    pub filename: String,
    pub format: String,
    pub content_url: String,
    pub meta_url: Option<String>,
    pub supports_search: bool,
    pub supports_navigation: bool,
    pub supports_inline_render: bool,
}

/// GET /api/status — Server status and content inventory
pub async fn status(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> Result<Json<StatusResponse>, StatusCode> {
    let show_paths = crate::auth::can_view_system_details(&state, &headers);
    let config = Arc::clone(&state.config);
    let content_count = run_blocking(move || {
        Ok(ContentCountResponse {
            maps: count_files(config.maps_dir()),
            books: count_files(config.books_dir()),
            poi: count_files(config.poi_dir()),
            models: count_files(config.models_dir()),
            misc: count_files(config.misc_dir()),
        })
    })
    .await?;

    Ok(Json(StatusResponse {
        version: env!("CARGO_PKG_VERSION").to_string(),
        status: "running".to_string(),
        data_dir: visible_path(show_paths, &state.config.data_dir),
        content_count,
        tls: TlsStatusResponse {
            enabled: state.config.server.tls.is_enabled(),
            mode: state.config.server.tls.mode_label(),
            fingerprint_sha256: if show_paths {
                state.config.server.tls.fingerprint_sha256.clone()
            } else {
                None
            },
        },
    }))
}

/// GET /api/config — Current configuration
pub async fn config(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> Json<ConfigResponse> {
    let show = crate::auth::can_view_system_details(&state, &headers);
    let config = &state.config;
    Json(ConfigResponse {
        data_dir: visible_path(show, &config.data_dir),
        server_host: if show { config.server.host.clone() } else { String::new() },
        server_port: config.server.port,
        directories: DirectoriesResponse {
            maps: visible_path(show, &config.maps_dir()),
            books: visible_path(show, &config.books_dir()),
            poi: visible_path(show, &config.poi_dir()),
            inbox: visible_path(show, &config.inbox_dir()),
            models: visible_path(show, &config.models_dir()),
            misc: visible_path(show, &config.misc_dir()),
        },
    })
}

/// Render a filesystem path for API output, or an empty string when the
/// caller is not allowed to see host details (see
/// `auth::can_view_system_details`).
fn visible_path(show: bool, path: &FsPath) -> String {
    if show {
        path.display().to_string()
    } else {
        String::new()
    }
}

/// GET /api/settings — Current persisted application settings
pub async fn get_settings(State(state): State<Arc<AppState>>) -> Json<AppSettings> {
    Json(state.settings_manager.current())
}

/// PUT /api/settings — Replace persisted application settings
pub async fn update_settings(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<UpdateSettingsRequest>,
) -> Result<Json<AppSettings>, StatusCode> {
    let updated = state
        .settings_manager
        .merge(payload.location, payload.modules)
        .map_err(|error| {
            warn!("Failed to persist settings: {}", error);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    let timeout_secs = resolve_download_request_timeout_secs(&updated);
    state
        .download_manager
        .set_request_timeout_secs(timeout_secs)
        .await;

    Ok(Json(updated))
}

/// GET /api/storage — Get storage usage information
pub async fn get_storage(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> Result<Json<StorageResponse>, StatusCode> {
    let show = crate::auth::can_view_system_details(&state, &headers);
    let mut storage = run_blocking(move || Ok(compute_storage(&state))).await?;
    if !show {
        // Per-category usage stays public (Home cards); host path and disk
        // capacity are admin-only details.
        storage.data_dir = String::new();
        storage.free_bytes = None;
        storage.free_human = None;
        storage.capacity_bytes = None;
        storage.capacity_human = None;
    }
    Ok(Json(storage))
}

fn compute_storage(state: &AppState) -> StorageResponse {
    let mut by_category = std::collections::HashMap::new();

    let data_dir_info = get_dir_size(state.config.data_dir.clone());

    let maps_info = get_dir_size(state.config.maps_dir());
    by_category.insert(
        "maps".to_string(),
        StorageCategoryInfo {
            bytes: maps_info.0,
            human: format_bytes(maps_info.0),
            files: maps_info.1,
        },
    );

    let books_info = get_dir_size(state.config.books_dir());
    by_category.insert(
        "books".to_string(),
        StorageCategoryInfo {
            bytes: books_info.0,
            human: format_bytes(books_info.0),
            files: books_info.1,
        },
    );

    let poi_info = get_dir_size(state.config.poi_dir());
    by_category.insert(
        "poi".to_string(),
        StorageCategoryInfo {
            bytes: poi_info.0,
            human: format_bytes(poi_info.0),
            files: poi_info.1,
        },
    );

    let models_info = get_dir_size(state.config.models_dir());
    by_category.insert(
        "models".to_string(),
        StorageCategoryInfo {
            bytes: models_info.0,
            human: format_bytes(models_info.0),
            files: models_info.1,
        },
    );

    let misc_info = get_dir_size(state.config.misc_dir());
    by_category.insert(
        "misc".to_string(),
        StorageCategoryInfo {
            bytes: misc_info.0,
            human: format_bytes(misc_info.0),
            files: misc_info.1,
        },
    );

    let (free_bytes, capacity_bytes) = match get_disk_space(&state.config.data_dir) {
        Ok((free, total)) => (Some(free), Some(total)),
        Err(error) => {
            warn!(
                "Failed to read disk space for data directory {}: {}",
                state.config.data_dir.display(),
                error
            );
            (None, None)
        }
    };

    let total_bytes = data_dir_info.0;

    StorageResponse {
        data_dir: state.config.data_dir.display().to_string(),
        total_bytes,
        total_human: format_bytes(total_bytes),
        free_bytes,
        free_human: free_bytes.map(format_bytes),
        capacity_bytes,
        capacity_human: capacity_bytes.map(format_bytes),
        by_category,
    }
}

/// GET /api/content/maps — List available maps
pub async fn list_maps(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> Result<Json<Vec<ContentMetadata>>, StatusCode> {
    let show_paths = crate::auth::can_view_system_details(&state, &headers);
    list_content_files(state.config.maps_dir(), ContentType::Map, show_paths).await
}

/// GET /api/maps/tiles/:filename/:z/:x/:y — Serve a single tile from an MBTiles archive
pub async fn serve_mbtile(
    State(state): State<Arc<AppState>>,
    Path((filename, z, x, y)): Path<(String, u32, u32, u32)>,
) -> Result<Response, StatusCode> {
    let sanitized = sanitize_upload_filename(&filename).ok_or(StatusCode::BAD_REQUEST)?;
    let ext = FsPath::new(&sanitized)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext != "mbtiles" {
        return Err(StatusCode::BAD_REQUEST);
    }

    let path = state.config.maps_dir().join(&sanitized);
    if !path.exists() {
        return Err(StatusCode::NOT_FOUND);
    }

    let pool = Arc::clone(&state.mbtiles_pool);
    let tile_data: Option<(Vec<u8>, String)> = tokio::task::spawn_blocking(move || {
        // MBTiles uses TMS y-axis (bottom-up); flip y for XYZ convention.
        // Use checked_shl to avoid panicking on oversized zoom values.
        let zoom_size = 1u32.checked_shl(z)?;
        if x >= zoom_size || y >= zoom_size {
            return None;
        }
        let tms_y = zoom_size - 1 - y;

        let pooled = pool.checkout(&path).ok()?;
        let queried = pooled.conn.query_row(
            "SELECT tile_data FROM tiles WHERE zoom_level = ?1 AND tile_column = ?2 AND tile_row = ?3",
            rusqlite::params![z, x, tms_y],
            |row| row.get::<_, Vec<u8>>(0),
        );
        let format = pooled.format.clone();
        // A missing tile is a normal outcome; only reuse connections that
        // did not hit a real SQLite error.
        match queried {
            Ok(data) => {
                pool.checkin(pooled);
                Some((data, format))
            }
            Err(rusqlite::Error::QueryReturnedNoRows) => {
                pool.checkin(pooled);
                None
            }
            Err(_) => None,
        }
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    match tile_data {
        None => Err(StatusCode::NOT_FOUND),
        Some((data, format)) => {
            let content_type = match format.as_str() {
                "pbf" | "mvt" => "application/x-protobuf",
                "png" => "image/png",
                "jpg" | "jpeg" => "image/jpeg",
                "webp" => "image/webp",
                _ => "application/octet-stream",
            };
            let is_vector = matches!(format.as_str(), "pbf" | "mvt");
            let is_gzip = data.len() >= 2 && data[0] == 0x1f && data[1] == 0x8b;
            let mut builder = Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, HeaderValue::from_static(content_type))
                .header(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=86400"));
            if is_vector && is_gzip {
                builder = builder.header(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
            }
            Ok(builder.body(Body::from(data)).unwrap())
        }
    }
}

/// GET /api/maps/tiles/:filename/metadata — Return MBTiles metadata as JSON
pub async fn serve_mbtiles_metadata(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let sanitized = sanitize_upload_filename(&filename).ok_or(StatusCode::BAD_REQUEST)?;
    let ext = FsPath::new(&sanitized)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext != "mbtiles" {
        return Err(StatusCode::BAD_REQUEST);
    }

    let path = state.config.maps_dir().join(&sanitized);
    if !path.exists() {
        return Err(StatusCode::NOT_FOUND);
    }

    let pool = Arc::clone(&state.mbtiles_pool);
    let metadata = tokio::task::spawn_blocking(move || {
        let pooled = pool.checkout(&path).ok()?;
        let mut map = serde_json::Map::new();
        {
            let mut stmt = pooled.conn.prepare("SELECT name, value FROM metadata").ok()?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .ok()?;
            for row in rows.flatten() {
                map.insert(row.0, serde_json::Value::String(row.1));
            }
        }
        // The pool's format is normalised (lower case, `jpeg` → `jpg`) and
        // sniffed from the tiles when the archive declares none, so clients
        // pick the same vector/raster mode the tile endpoint serves.
        map.insert(
            "format".to_string(),
            serde_json::Value::String(pooled.format.clone()),
        );
        pool.checkin(pooled);
        Some(serde_json::Value::Object(map))
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(metadata))
}

/// GET /api/content/books — List available books
pub async fn list_books(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> Result<Json<Vec<ContentMetadata>>, StatusCode> {
    let show_paths = crate::auth::can_view_system_details(&state, &headers);
    list_content_files(state.config.books_dir(), ContentType::Book, show_paths).await
}

/// GET /api/content/poi — List available POI datasets
pub async fn list_poi(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> Result<Json<Vec<ContentMetadata>>, StatusCode> {
    let show_paths = crate::auth::can_view_system_details(&state, &headers);
    list_content_files(state.config.poi_dir(), ContentType::Poi, show_paths).await
}

/// PUT /api/poi/:filename — Create or overwrite a GeoJSON POI file
pub async fn save_poi_file(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
    axum::extract::Json(body): axum::extract::Json<serde_json::Value>,
) -> Result<StatusCode, StatusCode> {
    let sanitized = sanitize_upload_filename(&filename).ok_or(StatusCode::BAD_REQUEST)?;

    if sanitized == "." || sanitized == ".." {
        return Err(StatusCode::BAD_REQUEST);
    }

    if sanitized.contains('/') || sanitized.contains('\\') {
        return Err(StatusCode::BAD_REQUEST);
    }

    let lower = sanitized.to_lowercase();
    if !lower.ends_with(".geojson") && !lower.ends_with(".json") {
        return Err(StatusCode::BAD_REQUEST);
    }

    // Validate that the body is a GeoJSON FeatureCollection with an array features field.
    let is_feature_collection = body.get("type")
        .and_then(|v| v.as_str())
        .map(|t| t == "FeatureCollection")
        .unwrap_or(false);
    let has_features_array = body.get("features")
        .map(|v| v.is_array())
        .unwrap_or(false);
    if !is_feature_collection || !has_features_array {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }

    let dir = state.config.poi_dir();
    tokio::fs::create_dir_all(&dir).await.map_err(|e| {
        error!("Failed to create poi directory {}: {}", dir.display(), e);
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    let file_path = dir.join(&sanitized);

    let content = serde_json::to_vec_pretty(&body).map_err(|e| {
        error!("Failed to serialize POI data: {}", e);
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    if let Ok(meta) = tokio::fs::symlink_metadata(&file_path).await {
        if meta.file_type().is_symlink() {
            error!(
                "Refusing to write POI file via symlink {}",
                file_path.display()
            );
            return Err(StatusCode::BAD_REQUEST);
        }
    }

    // Never truncate the old file first: a full disk or power cut would lose
    // the user's points and tracks.
    run_blocking(move || {
        types::write_atomic(&file_path, &content).map_err(|e| {
            error!("Failed to write POI file: {:#}", e);
            StatusCode::INTERNAL_SERVER_ERROR
        })
    })
    .await?;

    Ok(StatusCode::NO_CONTENT)
}

/// GET /api/content/models — List available local GGUF models
pub async fn list_models(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> Result<Json<Vec<ContentMetadata>>, StatusCode> {
    let show_paths = crate::auth::can_view_system_details(&state, &headers);
    list_content_files(state.config.models_dir(), ContentType::Model, show_paths).await
}

/// GET /api/content/misc — List available generic files
pub async fn list_misc(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> Result<Json<Vec<ContentMetadata>>, StatusCode> {
    let show_paths = crate::auth::can_view_system_details(&state, &headers);
    list_content_files(state.config.misc_dir(), ContentType::Misc, show_paths).await
}

/// GET /api/models — List model registry entries and load states
pub async fn ai_list_models(
    State(state): State<Arc<AppState>>,
) -> Result<Json<Vec<crate::ai::types::ModelRegistryEntry>>, StatusCode> {
    let models = state.model_manager.list_models().await.map_err(|error| {
        error!("Failed to list models: {}", error);
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    Ok(Json(models))
}

/// POST /api/models/upload — Upload a GGUF model into inbox before import
pub async fn ai_upload_model(
    State(state): State<Arc<AppState>>,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<UploadModelResponse>), StatusCode> {
    while let Some(mut field) = multipart.next_field().await.map_err(|error| {
        warn!("Invalid multipart payload while uploading model: {}", error);
        StatusCode::BAD_REQUEST
    })? {
        if field.name() != Some("file") {
            continue;
        }

        let raw_name = field.file_name().ok_or(StatusCode::BAD_REQUEST)?;
        let filename = sanitize_upload_filename(raw_name).ok_or(StatusCode::BAD_REQUEST)?;

        if !filename.to_ascii_lowercase().ends_with(".gguf") {
            return Err(StatusCode::BAD_REQUEST);
        }

        let target_path = state.config.inbox_dir().join(&filename);
        let part_path = state.config.inbox_dir().join(format!("{}.part", Uuid::new_v4()));

        let mut file = tokio::fs::File::create(&part_path)
            .await
            .map_err(|error| {
                error!(
                    "Failed to create upload part file {}: {}",
                    part_path.display(),
                    error
                );
                StatusCode::INTERNAL_SERVER_ERROR
            })?;

        let mut size_bytes = 0u64;
        let mut magic = Vec::with_capacity(4);
        let mut magic_checked = false;

        while let Some(chunk) = field.chunk().await.map_err(|error| {
            warn!("Failed to read upload stream chunk: {}", error);
            let _ = std::fs::remove_file(&part_path);
            StatusCode::BAD_REQUEST
        })? {
            if !magic_checked {
                let needed = 4usize.saturating_sub(magic.len());
                if needed > 0 {
                    magic.extend_from_slice(&chunk[..chunk.len().min(needed)]);
                }
                if magic.len() == 4 {
                    magic_checked = true;
                    if magic.as_slice() != b"GGUF" {
                        let _ = tokio::fs::remove_file(&part_path).await;
                        return Err(StatusCode::UNPROCESSABLE_ENTITY);
                    }
                }
            }

            file.write_all(&chunk).await.map_err(|error| {
                error!(
                    "Failed to write upload part file {}: {}",
                    part_path.display(),
                    error
                );
                let _ = std::fs::remove_file(&part_path);
                StatusCode::INTERNAL_SERVER_ERROR
            })?;
            size_bytes += chunk.len() as u64;
        }

        if magic.len() < 4 {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }

        file.flush().await.map_err(|error| {
            error!(
                "Failed to flush upload part file {}: {}",
                part_path.display(),
                error
            );
            let _ = std::fs::remove_file(&part_path);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;
        drop(file);

        tokio::fs::rename(&part_path, &target_path)
            .await
            .map_err(|error| {
                error!(
                    "Failed to rename {} to {}: {}",
                    part_path.display(),
                    target_path.display(),
                    error
                );
                let _ = std::fs::remove_file(&part_path);
                StatusCode::INTERNAL_SERVER_ERROR
            })?;

        return Ok((
            StatusCode::CREATED,
            Json(UploadModelResponse {
                filename,
                stored_in: target_path.display().to_string(),
                size_bytes,
            }),
        ));
    }

    Err(StatusCode::BAD_REQUEST)
}

/// POST /api/import/upload — Upload a supported content file into inbox before import
pub async fn upload_file_to_import(
    State(state): State<Arc<AppState>>,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<UploadFileResponse>), (StatusCode, Json<ErrorMessageResponse>)> {
    while let Some(mut field) = multipart.next_field().await.map_err(|error| {
        warn!(
            "Invalid multipart payload while uploading import file: {}",
            error
        );
        import_err(StatusCode::BAD_REQUEST, "Invalid upload request.")
    })? {
        if field.name() != Some("file") {
            continue;
        }

        let raw_name = field
            .file_name()
            .ok_or_else(|| import_err(StatusCode::BAD_REQUEST, "No filename provided."))?;
        let filename = sanitize_upload_filename(raw_name)
            .ok_or_else(|| import_err(StatusCode::BAD_REQUEST, "Invalid filename."))?;
        let detected_type = detect_content_type(&filename).ok_or_else(|| {
            import_err(
                StatusCode::BAD_REQUEST,
                "Unsupported file type. Accepted: .pmtiles, .mbtiles, .epub, .pdf, .mobi, .md, .zim, \
                 .fgb, .geojson, .json, .gguf, .txt, .csv, .zip, .7z, .log, .exe, .msi, .deb, \
                 .rpm, .apk, .dmg, .pkg, and .appimage.",
            )
        })?;

        let target_path = state.config.inbox_dir().join(&filename);
        let part_path = state.config.inbox_dir().join(format!("{}.part", Uuid::new_v4()));

        let mut file = tokio::fs::File::create(&part_path)
            .await
            .map_err(|error| {
                error!(
                    "Failed to create upload part file {}: {}",
                    part_path.display(),
                    error
                );
                import_err(StatusCode::INTERNAL_SERVER_ERROR, "Server error. Please try again.")
            })?;

        let mut size_bytes = 0u64;
        let mut magic = Vec::with_capacity(16);

        while let Some(chunk) = field.chunk().await.map_err(|error| {
            warn!("Failed to read upload stream chunk: {}", error);
            let _ = std::fs::remove_file(&part_path);
            import_err(StatusCode::BAD_REQUEST, "Upload stream failed. Please retry.")
        })? {
            let needed = 16usize.saturating_sub(magic.len());
            if needed > 0 {
                magic.extend_from_slice(&chunk[..chunk.len().min(needed)]);
            }

            file.write_all(&chunk).await.map_err(|error| {
                error!(
                    "Failed to write upload part file {}: {}",
                    part_path.display(),
                    error
                );
                let _ = std::fs::remove_file(&part_path);
                import_err(StatusCode::INTERNAL_SERVER_ERROR, "Server error. Please try again.")
            })?;
            size_bytes += chunk.len() as u64;
        }

        if size_bytes == 0 {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(import_err(StatusCode::BAD_REQUEST, "The uploaded file is empty."));
        }

        if !validate_upload_magic(&filename, detected_type, &magic) {
            let _ = tokio::fs::remove_file(&part_path).await;
            return Err(import_err(
                StatusCode::UNPROCESSABLE_ENTITY,
                "File content does not match the expected format for this file type. \
                 The file may be corrupt or have the wrong extension.",
            ));
        }

        file.flush().await.map_err(|error| {
            error!(
                "Failed to flush upload part file {}: {}",
                part_path.display(),
                error
            );
            let _ = std::fs::remove_file(&part_path);
            import_err(StatusCode::INTERNAL_SERVER_ERROR, "Server error. Please try again.")
        })?;
        drop(file);

        tokio::fs::rename(&part_path, &target_path)
            .await
            .map_err(|error| {
                error!(
                    "Failed to rename {} to {}: {}",
                    part_path.display(),
                    target_path.display(),
                    error
                );
                let _ = std::fs::remove_file(&part_path);
                import_err(StatusCode::INTERNAL_SERVER_ERROR, "Server error. Please try again.")
            })?;

        return Ok((
            StatusCode::CREATED,
            Json(UploadFileResponse {
                filename,
                stored_in: target_path.display().to_string(),
                size_bytes,
                detected_type: Some(detected_type),
            }),
        ));
    }

    Err(import_err(StatusCode::BAD_REQUEST, "No file field found in upload request."))
}

fn import_err(status: StatusCode, msg: &str) -> (StatusCode, Json<ErrorMessageResponse>) {
    (
        status,
        Json(ErrorMessageResponse {
            message: msg.to_string(),
        }),
    )
}

/// POST /api/models/import — Import a model from inbox/misc into models with GGUF validation
pub async fn ai_import_model(
    State(state): State<Arc<AppState>>,
    Json(req): Json<ImportModelRequest>,
) -> Result<Json<ImportModelResponse>, (StatusCode, Json<ErrorMessageResponse>)> {
    let imported_path = state
        .model_manager
        .import_model(&req.filename, &req.source)
        .await
        .map_err(model_error_response)?;

    Ok(Json(ImportModelResponse {
        filename: req.filename,
        imported_to: imported_path.display().to_string(),
    }))
}

/// POST /api/models/:filename/load — Load GGUF model into memory
pub async fn ai_load_model(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
) -> Result<Json<LoadModelResponse>, (StatusCode, Json<ErrorMessageResponse>)> {
    state
        .model_manager
        .load_model(&filename)
        .await
        .map_err(model_error_response)?;

    Ok(Json(LoadModelResponse {
        filename,
        state: crate::ai::types::ModelLoadState::Ready,
    }))
}

/// DELETE /api/models/:filename/load — Unload model from memory
pub async fn ai_unload_model(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
) -> Json<LoadModelResponse> {
    state.model_manager.unload_model(&filename).await;
    Json(LoadModelResponse {
        filename,
        state: crate::ai::types::ModelLoadState::Unloaded,
    })
}

/// GET /api/models/:filename/health — Get model health state
pub async fn ai_model_health(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
) -> Json<ModelHealthResponse> {
    Json(state.model_manager.health(&filename).await)
}

/// GET /api/models/:filename/infer/stream — Token stream via SSE
pub async fn ai_infer_stream(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
    Query(query): Query<InferStreamQuery>,
) -> Result<Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>>, StatusCode> {
    run_inference_stream(state, filename, query.into()).await
}

/// POST /api/models/:filename/infer/stream — Same as the GET variant, with
/// the request (including conversation history) in a JSON body. Inference
/// reads the loaded model only and changes no server state, so it is public
/// like the GET form.
pub async fn ai_infer_stream_post(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
    Json(body): Json<InferStreamBody>,
) -> Result<Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>>, StatusCode> {
    run_inference_stream(state, filename, body).await
}

/// Conversation turns beyond this are dropped before prompt fitting; the
/// context window keeps far fewer anyway.
const MAX_HISTORY_MESSAGES: usize = 200;

async fn run_inference_stream(
    state: Arc<AppState>,
    filename: String,
    query: InferStreamBody,
) -> Result<Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>>, StatusCode> {
    let temperature = query.temperature.unwrap_or(DEFAULT_ASSISTANT_TEMPERATURE);
    let max_tokens = query
        .max_tokens
        .unwrap_or(DEFAULT_ASSISTANT_MAX_TOKENS)
        .clamp(1, 4096);
    let num_ctx = query
        .num_ctx
        .unwrap_or_else(|| resolve_assistant_num_ctx(&state.settings_manager.current()))
        .clamp(256, 32768);

    let skip = query.history.len().saturating_sub(MAX_HISTORY_MESSAGES);
    let history: Vec<(String, String)> = query
        .history
        .into_iter()
        .skip(skip)
        .map(|m| (m.role, m.text))
        .collect();

    // "Ask your library": check the model first so an unloaded model fails
    // fast (409) without paying for retrieval.
    let library = if query.use_library.unwrap_or(false) {
        state
            .model_manager
            .ensure_inference_ready(&filename)
            .await
            .map_err(|error| map_model_error_to_status(&error))?;
        let limit = query
            .sources_limit
            .unwrap_or(crate::ai::retrieval::DEFAULT_SOURCES_LIMIT)
            .clamp(1, crate::ai::retrieval::MAX_SOURCES_LIMIT);
        Some(retrieve_library_passages(state.config.books_dir(), state.fulltext.reader_dir(), query.prompt.clone(), limit).await)
    } else {
        None
    };

    let config = Arc::clone(&state.config);
    let app_context = run_blocking(move || Ok(build_content_catalog_summary(&config))).await?;

    let started = state
        .model_manager
        .infer_stream(
            &filename,
            crate::ai::manager::InferRequest {
                prompt: query.prompt,
                temperature,
                max_tokens,
                num_ctx,
                history,
                app_context,
                library,
            },
        )
        .await
        .map_err(|error| map_model_error_to_status(&error))?;

    // The `sources` event (only when the library was requested) precedes
    // every token so the UI can link citations while text streams in.
    let sources_stream = tokio_stream::iter(started.sources.map(|sources| {
        Ok::<Event, Infallible>(
            Event::default()
                .event("sources")
                .json_data(&sources)
                .unwrap_or_else(|_| Event::default().event("sources").data("[]")),
        )
    }));
    // `status: waiting` tells the UI the model is busy with another request.
    // Dropping this stream (client gone) closes the channel, which stops
    // inference at its next chunk or token (see `spawn_quantized_inference`).
    let token_stream = ReceiverStream::new(started.tokens).map(|item| {
        Ok::<Event, Infallible>(match item {
            crate::ai::manager::InferEvent::Waiting => Event::default().event("status").data("waiting"),
            crate::ai::manager::InferEvent::LengthLimit => Event::default().event("status").data("length_limit"),
            crate::ai::manager::InferEvent::Token(token) => Event::default().event("token").data(token),
        })
    });
    let done_stream = tokio_stream::iter(vec![Ok::<Event, Infallible>(
        Event::default().event("done"),
    )]);
    let stream = sources_stream.chain(token_stream).chain(done_stream);

    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

/// Retrieve library passages for the assistant on the blocking pool, bounded
/// by the retrieval time budget plus a small grace period. Failures and
/// timeouts degrade to "no sources" rather than failing the request.
async fn retrieve_library_passages(
    books_dir: std::path::PathBuf,
    index_dir: Option<std::path::PathBuf>,
    prompt: String,
    limit: usize,
) -> Vec<crate::ai::retrieval::Passage> {
    let limits = crate::ai::retrieval::RetrievalLimits::default();
    let hard_limit = limits.time_budget + std::time::Duration::from_millis(1500);
    let task = tokio::task::spawn_blocking(move || {
        crate::ai::retrieval::retrieve_with_index(&books_dir, index_dir.as_deref(), &prompt, limit, &limits)
    });
    match tokio::time::timeout(hard_limit, task).await {
        Ok(Ok(passages)) => passages,
        Ok(Err(error)) => {
            warn!("Library retrieval task failed: {}", error);
            Vec::new()
        }
        Err(_) => {
            warn!("Library retrieval exceeded its time budget; answering without sources");
            Vec::new()
        }
    }
}

/// POST /api/download — Create a new download task
///
/// Body: `{ "url": "...", "sha256": "<64 hex chars>"? }`. An empty `sha256`
/// is treated as absent; a malformed one is rejected with 400.
pub async fn create_download(
    State(state): State<Arc<AppState>>,
    Json(req): Json<CreateDownloadRequest>,
) -> Result<(StatusCode, Json<CreateDownloadResponse>), (StatusCode, Json<serde_json::Value>)> {
    let sha256 = match req.sha256.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        None => None,
        Some(value) => Some(downloader::normalize_sha256(value).ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "message": "sha256 must be 64 hexadecimal characters" })),
            )
        })?),
    };

    let source = DownloadSource::Url { url: req.url };
    let task_id = state
        .download_manager
        .create_task_with_options(source, downloader::DownloadOptions { sha256 })
        .await;

    Ok((
        StatusCode::CREATED,
        Json(CreateDownloadResponse { task_id }),
    ))
}

/// What a curated catalog entry points at when it has no fixed address.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CatalogLookup {
    /// Newest `<file>_YYYY-MM.zim` of the Kiwix book `name`.
    Kiwix { name: String, file: String },
    /// Region of the newest Protomaps world map.
    Map { bbox: [f64; 4], max_zoom: u8 },
}

/// `url` and `sha256` are absent for map regions: those are created with
/// `POST /api/download/map`.
#[derive(Default, Serialize)]
pub struct CatalogOffer {
    pub size: u64,
    pub url: Option<String>,
    pub sha256: Option<String>,
}

#[derive(Deserialize)]
pub struct CreateMapDownloadRequest {
    pub name: String,
    pub bbox: [f64; 4],
    pub max_zoom: u8,
}

type JsonError = (StatusCode, Json<serde_json::Value>);

fn coded_error(status: StatusCode, code: &str, message: impl std::fmt::Display) -> JsonError {
    (status, Json(serde_json::json!({ "code": code, "message": message.to_string() })))
}

fn catalog_error(error: downloader::catalog::CatalogError) -> JsonError {
    warn!("Catalog lookup failed: {}", error);
    match &error {
        downloader::catalog::CatalogError::Unreachable(_) => {
            coded_error(StatusCode::BAD_GATEWAY, "source_unreachable", error)
        }
        downloader::catalog::CatalogError::NotFound(_) => coded_error(StatusCode::NOT_FOUND, "source_changed", error),
    }
}

fn check_region(bbox: [f64; 4], max_zoom: u8) -> Result<(), JsonError> {
    if downloader::map_extract::is_valid_region(bbox, max_zoom) {
        return Ok(());
    }
    Err(coded_error(
        StatusCode::BAD_REQUEST,
        "invalid_region",
        "bbox must be [west, south, east, north] in degrees and max_zoom at most 15",
    ))
}

/// POST /api/catalog/lookup — Find the current file behind a catalog entry
/// and its size, without downloading it.
///
/// Admin-only: it makes the server contact Kiwix or Protomaps. Clients send
/// names and coordinates, never addresses.
pub async fn catalog_lookup(
    State(state): State<Arc<AppState>>,
    Json(request): Json<CatalogLookup>,
) -> Result<Json<CatalogOffer>, JsonError> {
    let manager = &state.download_manager;
    match request {
        CatalogLookup::Kiwix { name, file } => {
            if !downloader::catalog::is_valid_slug(&name) || !downloader::catalog::is_valid_slug(&file) {
                return Err(coded_error(StatusCode::BAD_REQUEST, "invalid_name", "invalid archive name"));
            }
            let file = manager.resolve_kiwix(&name, &file).await.map_err(catalog_error)?;
            Ok(Json(CatalogOffer { size: file.size, url: Some(file.url), sha256: file.sha256 }))
        }
        CatalogLookup::Map { bbox, max_zoom } => {
            check_region(bbox, max_zoom)?;
            let url = manager.latest_map_build().await.map_err(catalog_error)?;
            let size = manager.map_extract_size(&url, bbox, max_zoom).await.map_err(|error| {
                warn!("Map size lookup failed: {}", error);
                let code = match &error {
                    downloader::map_extract::ExtractError::Invalid(_) => "source_changed",
                    _ => "source_unreachable",
                };
                coded_error(StatusCode::BAD_GATEWAY, code, error)
            })?;
            Ok(Json(CatalogOffer { size, ..Default::default() }))
        }
    }
}

/// POST /api/download/map — Cut a region out of the newest world map into
/// `maps/<name>.pmtiles`.
pub async fn create_map_download(
    State(state): State<Arc<AppState>>,
    Json(request): Json<CreateMapDownloadRequest>,
) -> Result<(StatusCode, Json<CreateDownloadResponse>), JsonError> {
    check_region(request.bbox, request.max_zoom)?;
    if !downloader::catalog::is_valid_slug(&request.name) {
        return Err(coded_error(StatusCode::BAD_REQUEST, "invalid_name", "invalid map name"));
    }
    let url = state.download_manager.latest_map_build().await.map_err(catalog_error)?;
    let source = DownloadSource::MapExtract {
        url,
        name: request.name,
        bbox: request.bbox,
        max_zoom: request.max_zoom,
    };
    let task_id = state.download_manager.create_task(source).await;
    Ok((StatusCode::CREATED, Json(CreateDownloadResponse { task_id })))
}

// --- Download resume / retry -------------------------------------------------

/// POST /api/download/:task_id/retry — Re-queue a failed or cancelled URL
/// download, resuming from its kept partial file via HTTP `Range`.
///
/// Returns the re-queued task (200), 404 for an unknown task, and 409 when
/// the task cannot be retried (local import, still active, or completed).
pub async fn retry_download(
    State(state): State<Arc<AppState>>,
    Path(task_id): Path<String>,
) -> Result<Json<types::DownloadTask>, (StatusCode, Json<serde_json::Value>)> {
    match state.download_manager.retry_task(&task_id).await {
        Ok(task) => Ok(Json(task)),
        Err(downloader::RetryError::NotFound) => Err((
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "message": "download task not found" })),
        )),
        Err(downloader::RetryError::NotRetriable(reason)) => Err((
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "message": reason })),
        )),
        Err(downloader::RetryError::Persist(error)) => {
            error!("Failed to retry download task {}: {}", task_id, error);
            Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "message": "failed to save download state" })),
            ))
        }
    }
}

// --- End download resume / retry ---------------------------------------------

/// POST /api/import/download/:filename — Create local import task from inbox
pub async fn create_import_download(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
) -> Result<(StatusCode, Json<CreateDownloadResponse>), StatusCode> {
    let sanitized = sanitize_upload_filename(&filename).ok_or(StatusCode::BAD_REQUEST)?;
    let source_path = state.config.inbox_dir().join(&sanitized);

    let exists = tokio::fs::try_exists(&source_path).await.map_err(|error| {
        error!(
            "Failed to verify import source {}: {}",
            source_path.display(),
            error
        );
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    if !exists {
        return Err(StatusCode::NOT_FOUND);
    }

    let task_id = state
        .download_manager
        .create_task(DownloadSource::LocalFile { path: source_path })
        .await;

    Ok((
        StatusCode::CREATED,
        Json(CreateDownloadResponse { task_id }),
    ))
}

/// GET /api/download/:task_id/status — Get download task status
pub async fn get_download_status(
    State(state): State<Arc<AppState>>,
    Path(task_id): Path<String>,
    headers: axum::http::HeaderMap,
) -> Result<Json<types::DownloadTask>, StatusCode> {
    let mut task = state
        .download_manager
        .get_task(&task_id)
        .await
        .ok_or(StatusCode::NOT_FOUND)?;
    if !crate::auth::can_view_system_details(&state, &headers) {
        redact_task_paths(&mut task);
    }
    Ok(Json(task))
}

/// GET /api/downloads — List all download tasks
pub async fn list_downloads(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> Json<Vec<types::DownloadTask>> {
    let mut tasks = state.download_manager.list_tasks().await;
    if !crate::auth::can_view_system_details(&state, &headers) {
        tasks.iter_mut().for_each(redact_task_paths);
    }
    Json(tasks)
}

/// DELETE /api/download/:task_id — Cancel a download task
pub async fn cancel_download(
    State(state): State<Arc<AppState>>,
    Path(task_id): Path<String>,
) -> Result<StatusCode, StatusCode> {
    let cancelled = state
        .download_manager
        .cancel_task(&task_id)
        .await
        .map_err(|error| {
            error!("Failed to cancel download task {}: {}", task_id, error);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    if cancelled {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

/// DELETE /api/download/:task_id/dismiss — Dismiss (remove) a download task
pub async fn dismiss_download(
    State(state): State<Arc<AppState>>,
    Path(task_id): Path<String>,
) -> Result<StatusCode, StatusCode> {
    let dismissed = state
        .download_manager
        .dismiss_task(&task_id)
        .await
        .map_err(|error| {
            error!("Failed to dismiss download task {}: {}", task_id, error);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    if dismissed {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

/// DELETE /api/content/:content_type/:filename — Permanently delete a content file from disk
pub async fn delete_content_file(
    State(state): State<Arc<AppState>>,
    Path((content_type, filename)): Path<(String, String)>,
) -> Result<StatusCode, StatusCode> {
    let sanitized = sanitize_upload_filename(&filename).ok_or(StatusCode::BAD_REQUEST)?;

    // Defense-in-depth: reject any filename that still contains a path separator after
    // sanitization (sanitize_upload_filename uses Path::file_name which already strips
    // directory components, but this guard is explicit).
    if sanitized.contains('/') || sanitized.contains('\\') {
        return Err(StatusCode::BAD_REQUEST);
    }

    let dir = match content_type.as_str() {
        "maps" => state.config.maps_dir(),
        "books" => state.config.books_dir(),
        "poi" => state.config.poi_dir(),
        "models" => state.config.models_dir(),
        "misc" => state.config.misc_dir(),
        _ => return Err(StatusCode::BAD_REQUEST),
    };

    let file_path = dir.join(&sanitized);

    // Security: ensure the resolved path stays within the content directory
    let canonical_dir = std::fs::canonicalize(&dir).map_err(|error| {
        error!(
            "Failed to resolve content directory {}: {}",
            dir.display(),
            error
        );
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    let canonical_path = std::fs::canonicalize(&file_path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            StatusCode::NOT_FOUND
        } else {
            error!(
                "Failed to resolve content file path {}: {}",
                file_path.display(),
                error
            );
            StatusCode::INTERNAL_SERVER_ERROR
        }
    })?;
    if !canonical_path.starts_with(&canonical_dir) {
        return Err(StatusCode::BAD_REQUEST);
    }

    if content_type == "books" && crate::fulltext::is_valid_archive_name(&sanitized) {
        // Stop indexing the archive and drop its full-text index first, so
        // the indexer releases the file (required on Windows).
        let indexer = Arc::clone(&state.fulltext);
        let name = sanitized.clone();
        run_blocking(move || {
            indexer.forget_archive(&name, std::time::Duration::from_secs(10));
            Ok(())
        })
        .await?;
    }
    if content_type == "maps" && crate::places::is_valid_map_name(&sanitized) {
        // Same for the map's place index.
        let indexer = Arc::clone(&state.places);
        let name = sanitized.clone();
        run_blocking(move || {
            indexer.forget_map(&name, std::time::Duration::from_secs(10));
            Ok(())
        })
        .await?;
    }

    if content_type == "models" {
        // Free the model's memory (and its memory map, which locks the file
        // on Windows) instead of keeping a deleted model loaded.
        state.model_manager.unload_model(&sanitized).await;
    }

    tokio::fs::remove_file(&file_path).await.map_err(|error| {
        error!(
            "Failed to delete content file {}: {}",
            file_path.display(),
            error
        );
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    Ok(StatusCode::NO_CONTENT)
}

/// GET /api/content/:content_type/:filename/download — Download a content file from disk
///
/// The file is streamed from disk (never buffered in memory) so multi-gigabyte
/// ZIM archives and GGUF models can be downloaded safely. HTTP `Range`
/// requests are honoured, which lets browsers and download managers resume
/// interrupted transfers.
pub async fn download_content_file(
    State(state): State<Arc<AppState>>,
    Path((content_type, filename)): Path<(String, String)>,
    request: axum::extract::Request,
) -> Result<Response, StatusCode> {
    let sanitized = sanitize_upload_filename(&filename).ok_or(StatusCode::BAD_REQUEST)?;

    if sanitized.contains('/') || sanitized.contains('\\') {
        return Err(StatusCode::BAD_REQUEST);
    }

    let dir = match content_type.as_str() {
        "maps" => state.config.maps_dir(),
        "books" => state.config.books_dir(),
        "poi" => state.config.poi_dir(),
        "models" => state.config.models_dir(),
        "misc" => state.config.misc_dir(),
        _ => return Err(StatusCode::BAD_REQUEST),
    };

    let file_path = dir.join(&sanitized);

    let canonical_dir = tokio::fs::canonicalize(&dir).await.map_err(|error| {
        error!(
            "Failed to resolve content directory {}: {}",
            dir.display(),
            error
        );
        StatusCode::INTERNAL_SERVER_ERROR
    })?;
    let canonical_path = tokio::fs::canonicalize(&file_path).await.map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            StatusCode::NOT_FOUND
        } else {
            error!(
                "Failed to resolve content file path {}: {}",
                file_path.display(),
                error
            );
            StatusCode::INTERNAL_SERVER_ERROR
        }
    })?;
    if !canonical_path.starts_with(&canonical_dir) {
        return Err(StatusCode::BAD_REQUEST);
    }

    let is_file = tokio::fs::metadata(&canonical_path)
        .await
        .map(|metadata| metadata.is_file())
        .unwrap_or(false);
    if !is_file {
        return Err(StatusCode::NOT_FOUND);
    }

    // ServeFile streams the body in chunks and implements Range/If-Range,
    // Last-Modified and HEAD handling for us.
    let served = tower_http::services::ServeFile::new(&canonical_path)
        .oneshot(request)
        .await
        .map_err(|error| {
            error!(
                "Failed to stream content file {}: {}",
                canonical_path.display(),
                error
            );
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    let mut response = served.map(Body::new);
    if response.status().is_success() {
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/octet-stream"),
        );
        response.headers_mut().insert(
            header::CONTENT_DISPOSITION,
            attachment_content_disposition(&sanitized),
        );
    }

    Ok(response)
}

/// Build an `attachment` Content-Disposition header that preserves the
/// original filename, using an ASCII fallback plus an RFC 5987 `filename*`
/// parameter for non-ASCII names.
fn attachment_content_disposition(filename: &str) -> HeaderValue {
    let ascii_fallback: String = filename
        .chars()
        .map(|ch| {
            if ch.is_ascii_graphic() && ch != '"' && ch != '\\' && ch != ';' {
                ch
            } else if ch == ' ' {
                ' '
            } else {
                '_'
            }
        })
        .collect();

    let mut encoded = String::with_capacity(filename.len() * 3);
    for byte in filename.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'~') {
            encoded.push(*byte as char);
        } else {
            encoded.push_str(&format!("%{:02X}", byte));
        }
    }

    HeaderValue::from_str(&format!(
        "attachment; filename=\"{}\"; filename*=UTF-8''{}",
        ascii_fallback, encoded
    ))
    .unwrap_or_else(|_| HeaderValue::from_static("attachment"))
}

/// GET /api/reader/capabilities — Unified reader capabilities
pub async fn reader_capabilities() -> Json<ReaderCapabilitiesResponse> {
    Json(ReaderCapabilitiesResponse {
        module: "fyr-unified-reader".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        formats: vec![
            ReaderFormatCapabilities {
                format: "zim".to_string(),
                supported: true,
                supports_search: true,
                supports_navigation: true,
                supports_inline_render: true,
            },
            ReaderFormatCapabilities {
                format: "epub".to_string(),
                supported: true,
                supports_search: false,
                supports_navigation: true,
                supports_inline_render: true,
            },
            ReaderFormatCapabilities {
                format: "md".to_string(),
                supported: true,
                supports_search: false,
                supports_navigation: true,
                supports_inline_render: true,
            },
        ],
    })
}

/// GET /api/reader/open/:filename — Resolve unified reader descriptor for a book file
pub async fn reader_open(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
) -> Result<Json<ReaderOpenResponse>, StatusCode> {
    let sanitized = sanitize_upload_filename(&filename).ok_or(StatusCode::BAD_REQUEST)?;
    let format = reader_format_from_filename(&sanitized).ok_or(StatusCode::BAD_REQUEST)?;

    let source_path = state.config.books_dir().join(&sanitized);
    let exists = tokio::fs::try_exists(&source_path).await.map_err(|error| {
        error!(
            "Failed to check reader source {}: {}",
            source_path.display(),
            error
        );
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    if !exists {
        return Err(StatusCode::NOT_FOUND);
    }

    let (supports_search, supports_navigation, supports_inline_render) = match format {
        "zim" => (true, true, false),
        "epub" => (false, true, true),
        "md" => (false, true, true),
        "pdf" => (false, true, true),
        _ => (false, false, false),
    };

    let encoded = sanitized.clone();
    let content_url = format!("/docs/books/{}", encoded);
    let meta_url = if format == "zim" {
        Some(format!("/api/reader/zim/{}/meta", encoded))
    } else {
        None
    };

    Ok(Json(ReaderOpenResponse {
        filename: sanitized,
        format: format.to_string(),
        content_url,
        meta_url,
        supports_search,
        supports_navigation,
        supports_inline_render,
    }))
}

/// GET /api/reader/zim/:filename/meta — ZIM archive metadata for custom reader bootstrap
pub async fn reader_zim_meta(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
    headers: axum::http::HeaderMap,
) -> Result<Json<ZimArchiveMetaResponse>, StatusCode> {
    let show_paths = crate::auth::can_view_system_details(&state, &headers);
    let sanitized = sanitize_upload_filename(&filename).ok_or(StatusCode::BAD_REQUEST)?;
    if !sanitized.to_lowercase().ends_with(".zim") {
        return Err(StatusCode::BAD_REQUEST);
    }

    let source_path = state.config.books_dir().join(&sanitized);
    let metadata = tokio::fs::metadata(&source_path).await.map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            StatusCode::NOT_FOUND
        } else {
            error!(
                "Failed to read archive metadata {}: {}",
                source_path.display(),
                error
            );
            StatusCode::INTERNAL_SERVER_ERROR
        }
    })?;

    Ok(Json(ZimArchiveMetaResponse {
        filename: sanitized.clone(),
        size_bytes: metadata.len(),
        content_url: format!("/docs/books/{}", sanitized),
        source_path: visible_path(show_paths, &source_path),
    }))
}

/// GET /api/reader/zim/:filename/capabilities — ZIM adapter mode and feature availability
pub async fn reader_zim_capabilities(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
) -> Result<Json<ZimReaderCapabilitiesResponse>, StatusCode> {
    let sanitized = sanitize_upload_filename(&filename).ok_or(StatusCode::BAD_REQUEST)?;
    if !sanitized.to_lowercase().ends_with(".zim") {
        return Err(StatusCode::BAD_REQUEST);
    }

    let source_path = state.config.books_dir().join(&sanitized);
    let exists = tokio::fs::try_exists(&source_path).await.map_err(|error| {
        error!(
            "Failed to check ZIM archive existence {}: {}",
            source_path.display(),
            error
        );
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    if !exists {
        return Err(StatusCode::NOT_FOUND);
    }

    let probe_path = source_path.clone();
    let probe = run_blocking(move || Ok(probe_zim_archive(&probe_path))).await?;
    let (supports_native_render, mode) = match probe {
        Ok(()) => (true, "native"),
        Err(reason) => {
            warn!(
                "Native ZIM unavailable for {} because archive open failed: {}",
                source_path.display(),
                reason
            );
            (false, "native-unavailable")
        }
    };

    Ok(Json(ZimReaderCapabilitiesResponse {
        filename: sanitized.clone(),
        mode: mode.to_string(),
        supports_native_render,
        supports_search: supports_native_render,
        archive_url: format!("/docs/books/{}", sanitized),
    }))
}

/// GET /api/reader/zim/:filename/native/article?path=... — Resolve and render a native ZIM article payload
pub async fn reader_zim_native_article(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
    Query(query): Query<ZimNativeArticleQuery>,
) -> Result<Json<ZimNativeArticleResponse>, StatusCode> {
    let sanitized = sanitize_upload_filename(&filename).ok_or(StatusCode::BAD_REQUEST)?;
    if !sanitized.to_lowercase().ends_with(".zim") {
        return Err(StatusCode::BAD_REQUEST);
    }

    let source_path = state.config.books_dir().join(&sanitized);
    let requested_path = query
        .path
        .filter(|value| !normalize_zim_url(value).is_empty());

    let (path, title, mime_type, content) = run_blocking(move || {
        let zim = open_zim_archive(&source_path)?;

        let entry = if let Some(path) = requested_path {
            find_entry_by_path_flexible(&zim, &path).ok_or(StatusCode::NOT_FOUND)?
        } else {
            resolve_main_entry(&zim).ok_or(StatusCode::NOT_FOUND)?
        };

        let (path, title, mime_type, bytes) = resolve_entry_bytes(&zim, &entry)?;
        Ok((path, title, mime_type, String::from_utf8_lossy(&bytes).into_owned()))
    })
    .await?;

    Ok(Json(ZimNativeArticleResponse {
        filename: sanitized,
        path,
        title,
        mime_type,
        content,
    }))
}

/// GET /api/reader/zim/:filename/native/content/*path — Serve a native resource blob by ZIM path
pub async fn reader_zim_native_content(
    State(state): State<Arc<AppState>>,
    Path((filename, path)): Path<(String, String)>,
) -> Result<Response, StatusCode> {
    let sanitized = sanitize_upload_filename(&filename).ok_or(StatusCode::BAD_REQUEST)?;
    if !sanitized.to_lowercase().ends_with(".zim") {
        return Err(StatusCode::BAD_REQUEST);
    }

    let normalized_path = normalize_zim_url(&path);
    if normalized_path.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }

    let source_path = state.config.books_dir().join(&sanitized);
    let (mime_type, bytes) = run_blocking(move || {
        let zim = open_zim_archive(&source_path)?;
        let mut entry = content_path_lookup_variants(&path)
            .into_iter()
            .find_map(|candidate| find_any_entry_by_path(&zim, &candidate));

        if entry.is_none() && normalized_path.starts_with("_assets_/") {
            if let Some(filename_only) = normalized_path.rsplit('/').next() {
                entry = find_any_entry_by_basename(&zim, filename_only);
            }
        }

        let entry = entry.ok_or(StatusCode::NOT_FOUND)?;
        let (_, _, mime_type, bytes) = resolve_entry_bytes(&zim, &entry)?;
        Ok((mime_type, bytes))
    })
    .await?;

    let header_value = HeaderValue::from_str(&mime_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));

    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = StatusCode::OK;
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, header_value);
    Ok(response)
}

/// GET /api/reader/zim/:filename/native/search?q=...&limit=... — Search article titles/paths
pub async fn reader_zim_native_search(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
    Query(query): Query<ZimNativeSearchQuery>,
) -> Result<Json<ZimNativeSearchResponse>, StatusCode> {
    let sanitized = sanitize_upload_filename(&filename).ok_or(StatusCode::BAD_REQUEST)?;
    if !sanitized.to_lowercase().ends_with(".zim") {
        return Err(StatusCode::BAD_REQUEST);
    }

    let needle = query.q.trim();
    if needle.is_empty() {
        return Ok(Json(ZimNativeSearchResponse {
            filename: sanitized,
            query: String::new(),
            results: Vec::new(),
        }));
    }

    let source_path = state.config.books_dir().join(&sanitized);
    let archive_name = sanitized.clone();
    let needle_owned = needle.to_string();
    let limit = query.limit.unwrap_or(20).clamp(1, 100);
    let results = run_blocking(move || {
        search_zim_titles(&source_path, &archive_name, &needle_owned, limit)
    })
    .await?;

    Ok(Json(ZimNativeSearchResponse {
        filename: sanitized,
        query: needle.to_string(),
        results,
    }))
}

/// Scan a ZIM archive for articles whose title or path contains `needle`.
///
/// This walks the URL index linearly, which can take seconds on large
/// archives, so callers must run it via [`run_blocking`].
fn search_zim_titles(
    source_path: &FsPath,
    archive_name: &str,
    needle: &str,
    limit: usize,
) -> Result<Vec<ZimNativeSearchItem>, StatusCode> {
    let zim = open_zim_archive(source_path)?;
    if !allows_linear_scan(&zim) {
        return Ok(search_zim_title_prefix(&zim, needle, limit));
    }
    let needle_lower = needle.to_ascii_lowercase();

    let mut results: Vec<ZimNativeSearchItem> = Vec::new();
    let mut seen_paths = std::collections::HashSet::new();
    for entry_result in zim.iterate_by_urls() {
        let entry = match entry_result {
            Ok(entry) => entry,
            Err(error) => {
                warn!(
                    "Skipping invalid ZIM entry while searching {}: {}",
                    archive_name, error
                );
                continue;
            }
        };

        if !is_searchable_article_entry(&entry) {
            continue;
        }

        let path = normalize_zim_url(&entry.url);
        if path.is_empty() || path.starts_with("_assets_/") {
            continue;
        }

        let title = if entry.title.is_empty() {
            entry.url.replace('_', " ")
        } else {
            entry.title.clone()
        };

        let title_norm = title.to_ascii_lowercase();
        let path_norm = path.to_ascii_lowercase();
        if !title_norm.contains(&needle_lower) && !path_norm.contains(&needle_lower) {
            continue;
        }

        let resolved = match resolve_redirect(&zim, entry, 0) {
            Ok(value) => value,
            Err(_) => continue,
        };

        let resolved_path = normalize_zim_url(&resolved.url);
        if resolved_path.is_empty() || resolved_path.starts_with("_assets_/") {
            continue;
        }

        if !seen_paths.insert(resolved_path.clone()) {
            continue;
        }

        let resolved_title = if resolved.title.is_empty() {
            resolved_path.replace('_', " ")
        } else {
            resolved.title.clone()
        };

        results.push(ZimNativeSearchItem {
            path: resolved_path,
            title: resolved_title,
        });
        if results.len() >= limit {
            break;
        }
    }

    Ok(results)
}

/// Title-prefix search for archives too large to scan: binary search in the
/// title-ordered article listing for the query as typed and with its first
/// letter capitalized (Wikipedia titles start upper case).
fn search_zim_title_prefix(zim: &Zim, needle: &str, limit: usize) -> Vec<ZimNativeSearchItem> {
    // The v1 listing holds only articles, ordered by title. Older archives
    // have only the v0 listing of every entry, ordered by namespace and then
    // title, so there the search is confined to the `A` namespace.
    let (listing, namespace) = match zim.article_list_by_title() {
        Ok(Some(listing)) => (listing, None),
        _ => match zim.entry_list_by_title() {
            Ok(Some(listing)) => (listing, Some(Namespace::Articles)),
            _ => return Vec::new(),
        },
    };
    let len = listing.len().unwrap_or(0);
    let entry_at = |pos: usize| -> Option<DirectoryEntry> {
        let idx = listing.get(pos).ok()??;
        zim.get_by_url_index(idx).ok()
    };
    let display = |entry: &DirectoryEntry| -> String {
        if entry.title.is_empty() {
            entry.url.replace('_', " ")
        } else {
            entry.title.clone()
        }
    };

    let typed = needle.replace('_', " ");
    let mut prefixes = vec![typed.clone()];
    let mut chars = typed.chars();
    if let Some(first) = chars.next() {
        let capitalized: String = first.to_uppercase().chain(chars).collect();
        if capitalized != typed {
            prefixes.insert(0, capitalized);
        }
    }

    let mut results = Vec::new();
    let mut seen_paths = std::collections::HashSet::new();
    for prefix in &prefixes {
        let start = crate::ai::retrieval::lower_bound(len, |pos| {
            entry_at(pos).is_some_and(|entry| match namespace {
                Some(ns) => {
                    (entry.namespace.as_byte(), display(&entry).as_str())
                        < (ns.as_byte(), prefix.as_str())
                }
                None => display(&entry).as_str() < prefix.as_str(),
            })
        });
        // Bound the walk: redirects and duplicates are skipped, not counted.
        for pos in start..len.min(start + limit * 4) {
            if results.len() >= limit {
                return results;
            }
            let Some(entry) = entry_at(pos) else { break };
            if namespace.is_some_and(|ns| entry.namespace != ns)
                || !display(&entry).starts_with(prefix.as_str())
            {
                break;
            }
            let Ok(resolved) = resolve_redirect(zim, entry, 0) else {
                continue;
            };
            let path = normalize_zim_url(&resolved.url);
            if path.is_empty() || path.starts_with("_assets_/") || !seen_paths.insert(path.clone()) {
                continue;
            }
            results.push(ZimNativeSearchItem {
                title: display(&resolved),
                path,
            });
        }
    }
    results
}

/// GET / — Fallback handler for SPA (serves index.html)
/// This enables client-side routing in Vue
pub async fn serve_index(State(state): State<Arc<AppState>>, uri: axum::http::Uri) -> Response {
    // Unknown API routes and unpublished data paths (settings.json, inbox/,
    // models/, ...) must not masquerade as the SPA shell.
    if is_non_spa_path(uri.path()) {
        return StatusCode::NOT_FOUND.into_response();
    }

    let index_path = state.static_dir.join("index.html");

    match tokio::fs::read_to_string(&index_path).await {
        Ok(content) => Html(content).into_response(),
        Err(err) => {
            error!(
                "Failed to read SPA index at {}: {}",
                index_path.display(),
                err
            );

            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Html("Fyr static frontend is unavailable: index.html not found.".to_string()),
            )
                .into_response()
        }
    }
}

// Helper functions

/// Run synchronous filesystem / archive work on Tokio's blocking pool.
///
/// Directory walks, EPUB/ZIM parsing and ZIM title scans can take seconds on
/// large archives or slow storage (SD cards). Running them inline would stall
/// an async worker thread and, on small boards with few cores, freeze map
/// tiles and every other request until the scan finishes.
pub(crate) async fn run_blocking<T, F>(work: F) -> Result<T, StatusCode>
where
    F: FnOnce() -> Result<T, StatusCode> + Send + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(work).await.map_err(|error| {
        error!("Blocking task failed: {}", error);
        StatusCode::INTERNAL_SERVER_ERROR
    })?
}

fn is_non_spa_path(path: &str) -> bool {
    ["/api", "/data"]
        .iter()
        .any(|prefix| path == *prefix || path.starts_with(&format!("{prefix}/")))
}

fn count_files(dir: std::path::PathBuf) -> usize {
    if !dir.exists() {
        return 0;
    }
    WalkDir::new(dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .count()
}

/// Return a sorted list of filenames present directly inside `dir`.
fn list_dir_filenames(dir: std::path::PathBuf) -> Vec<String> {
    if !dir.exists() {
        return Vec::new();
    }
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if path.is_file() {
                path.file_name()
                    .and_then(|n| n.to_str())
                    .map(|s| s.to_string())
            } else {
                None
            }
        })
        .collect();
    names.sort();
    names
}

/// Build a human-readable summary of the locally installed content library for
/// use in the assistant's system prompt.
fn build_content_catalog_summary(config: &types::Config) -> String {
    let mut lines: Vec<String> = Vec::new();

    let maps = list_dir_filenames(config.maps_dir());
    if !maps.is_empty() {
        lines.push(format!("- Maps ({}): {}", maps.len(), maps.join(", ")));
    }

    let books = list_dir_filenames(config.books_dir());
    if !books.is_empty() {
        // Use extracted titles when available, fall back to filenames
        let books_dir = config.books_dir();
        let book_descriptions: Vec<String> = books
            .iter()
            .map(|filename| {
                let format = crate::library::detect_format(filename);
                match format.and_then(|fmt| crate::library::extract_title(&books_dir.join(filename), fmt)) {
                    Some(title) => format!("{} ({})", title, filename),
                    None => filename.clone(),
                }
            })
            .collect();
        lines.push(format!("- Books ({}): {}", books.len(), book_descriptions.join(", ")));
    }

    let models = list_dir_filenames(config.models_dir());
    if !models.is_empty() {
        lines.push(format!("- Models ({}): {}", models.len(), models.join(", ")));
    }

    if lines.is_empty() {
        return String::new();
    }

    format!("Current local content library:\n{}", lines.join("\n"))
}

async fn list_content_files(
    dir: std::path::PathBuf,
    content_type: ContentType,
    show_paths: bool,
) -> Result<Json<Vec<ContentMetadata>>, StatusCode> {
    run_blocking(move || {
        let mut files = collect_content_files(dir, content_type);
        if !show_paths {
            for file in &mut files {
                file.file_path = std::path::PathBuf::from(&file.name);
            }
        }
        Ok(Json(files))
    })
    .await
}

/// Reduce a local import source path to its bare filename for callers that
/// may not see host paths.
fn redact_task_paths(task: &mut types::DownloadTask) {
    if let DownloadSource::LocalFile { path } = &mut task.source {
        if let Some(name) = path.file_name() {
            *path = std::path::PathBuf::from(name);
        }
    }
}

fn collect_content_files(dir: std::path::PathBuf, content_type: ContentType) -> Vec<ContentMetadata> {
    if !dir.exists() {
        return Vec::new();
    }

    let files: Vec<ContentMetadata> = WalkDir::new(dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter_map(|entry| {
            let path = entry.path().to_path_buf();
            let metadata = std::fs::metadata(&path).ok()?;
            let title = if content_type == ContentType::Book {
                extract_book_title(&path)
            } else {
                None
            };
            Some(ContentMetadata {
                id: path
                    .file_stem()
                    .and_then(|n| n.to_str())
                    .unwrap_or("unknown")
                    .to_string(),
                name: path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("unknown")
                    .to_string(),
                title,
                content_type,
                file_path: path,
                file_size: metadata.len(),
                checksum: None,
                created_at: chrono::Local::now().to_rfc3339(),
            })
        })
        .collect();

    files
}

/// Try to extract the human-readable title embedded in a book file.
/// Returns `None` if the format is unsupported or the title cannot be read.
fn extract_book_title(path: &FsPath) -> Option<String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match ext.as_str() {
        "epub" => crate::library::extract_epub_title(path),
        "zim" => crate::library::extract_zim_title(path),
        _ => None,
    }
}

fn get_dir_size(dir: std::path::PathBuf) -> (u64, usize) {
    if !dir.exists() {
        return (0, 0);
    }

    let mut total_size = 0u64;
    let mut file_count = 0usize;

    for entry in WalkDir::new(dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
    {
        if let Ok(metadata) = std::fs::metadata(entry.path()) {
            total_size += metadata.len();
            file_count += 1;
        }
    }

    (total_size, file_count)
}

fn get_disk_space(path: &FsPath) -> std::io::Result<(u64, u64)> {
    let free = fs2::available_space(path)?;
    let total = fs2::total_space(path)?;
    Ok((free, total))
}

fn format_bytes(bytes: u64) -> String {
    let sizes = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut index = 0;

    while size >= 1024.0 && index < sizes.len() - 1 {
        size /= 1024.0;
        index += 1;
    }

    format!("{:.2} {}", size, sizes[index])
}

fn map_model_error_to_status(error: &crate::ai::error::ModelError) -> StatusCode {
    use crate::ai::error::ModelError;
    match error {
        ModelError::NotFound(_) => StatusCode::NOT_FOUND,
        ModelError::InvalidFilename(_) => StatusCode::BAD_REQUEST,
        ModelError::InvalidExtension(_) => StatusCode::BAD_REQUEST,
        ModelError::InvalidMagic(_) => StatusCode::UNPROCESSABLE_ENTITY,
        ModelError::GgufParse(_) => StatusCode::UNPROCESSABLE_ENTITY,
        ModelError::MissingTokenizerMetadata(_) => StatusCode::UNPROCESSABLE_ENTITY,
        ModelError::NotLoaded(_) => StatusCode::CONFLICT,
        ModelError::ImportFailed(_) => StatusCode::INTERNAL_SERVER_ERROR,
        ModelError::InferenceFailed(_) => StatusCode::INTERNAL_SERVER_ERROR,
        ModelError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

fn model_error_response(
    error: crate::ai::error::ModelError,
) -> (StatusCode, Json<ErrorMessageResponse>) {
    let status = map_model_error_to_status(&error);
    (
        status,
        Json(ErrorMessageResponse {
            message: user_facing_model_error(&error),
        }),
    )
}

fn user_facing_model_error(error: &crate::ai::error::ModelError) -> String {
    let message = error.to_string();

    if message.contains("unknown dtype") {
        return "Unsupported GGUF tensor format in this model. It likely needs a newer runtime than the current Candle backend.".to_string();
    }

    if let Some(first_line) = message.lines().next() {
        return first_line.trim().to_string();
    }

    message
}

fn sanitize_upload_filename(filename: &str) -> Option<String> {
    let candidate = std::path::Path::new(filename)
        .file_name()
        .and_then(|value| value.to_str())?
        .trim();

    if candidate.is_empty() {
        return None;
    }

    Some(candidate.to_string())
}

fn detect_content_type(filename: &str) -> Option<ContentType> {
    let extension = FsPath::new(filename)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("");
    ContentType::from_extension(extension)
}

fn reader_format_from_filename(filename: &str) -> Option<&'static str> {
    let extension = FsPath::new(filename)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_lowercase();

    match extension.as_str() {
        "zim" => Some("zim"),
        "epub" => Some("epub"),
        "md" => Some("md"),
        "pdf" => Some("pdf"),
        // Accepted on upload but not rendered inline: the UI offers a download.
        "mobi" => Some("mobi"),
        _ => None,
    }
}

fn open_zim_archive(path: &std::path::Path) -> Result<Zim, StatusCode> {
    match std::panic::catch_unwind(AssertUnwindSafe(|| Zim::new(path))) {
        Ok(Ok(zim)) => Ok(zim),
        Ok(Err(error)) => {
            error!("Failed to open ZIM archive {}: {}", path.display(), error);
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
        Err(_) => {
            error!(
                "ZIM parser panicked while opening archive {}",
                path.display()
            );
            Err(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

fn probe_zim_archive(path: &std::path::Path) -> Result<(), String> {
    match std::panic::catch_unwind(AssertUnwindSafe(|| Zim::new(path))) {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(error)) => Err(error.to_string()),
        Err(_) => Err("zim parser panic".to_string()),
    }
}

/// Archives with at most this many directory entries may still be scanned
/// linearly as a last resort (title matches, `_assets_` basename matches).
/// Above it a scan costs seconds per request — a full Wikipedia has millions
/// of entries and a page pulls in dozens of resources — so lookups there use
/// only the binary searches over the path and title indexes.
const ZIM_LINEAR_SCAN_MAX_ENTRIES: u32 = 100_000;

/// Namespaces tried, in order, for a path that carries no namespace prefix:
/// `C` (new scheme, format 6.1+) and the old-scheme article, image and
/// layout namespaces.
const ZIM_CONTENT_NAMESPACES: [Namespace; 4] = [
    Namespace::UserContent,
    Namespace::Articles,
    Namespace::ImagesFile,
    Namespace::Layout,
];

fn allows_linear_scan(zim: &Zim) -> bool {
    zim.header.article_count <= ZIM_LINEAR_SCAN_MAX_ENTRIES
}

fn resolve_main_entry(zim: &Zim) -> Option<DirectoryEntry> {
    if let Ok(Some(entry)) = zim.main_page() {
        return Some(entry);
    }

    // No main page recorded: take the first article in the title listing, or
    // the first HTML entry of the content namespaces.
    if let Ok(Some(listing)) = zim.article_list_by_title() {
        if let Ok(Some(idx)) = listing.get(0) {
            if let Ok(entry) = zim.get_by_url_index(idx) {
                return resolve_redirect(zim, entry, 0).ok();
            }
        }
    }

    for namespace in [Namespace::Articles, Namespace::UserContent] {
        let Ok(range) = zim.namespace_range(namespace) else {
            continue;
        };
        for idx in range.take(1_000) {
            let Ok(entry) = zim.get_by_url_index(idx) else {
                continue;
            };
            let Ok(resolved) = resolve_redirect(zim, entry, 0) else {
                continue;
            };
            if is_searchable_article_entry(&resolved) {
                return Some(resolved);
            }
        }
    }
    None
}

/// Split an old-scheme path such as `A/Foo` or `-/s/style.css` into its
/// namespace and the path within it.
fn split_namespace_prefix(path: &str) -> Option<(Namespace, &str)> {
    let bytes = path.as_bytes();
    if bytes.len() < 3 || bytes[1] != b'/' || !b"-ABCIJMUVWX".contains(&bytes[0]) {
        return None;
    }
    Some((Namespace::from(bytes[0]), &path[2..]))
}

/// Exact lookup of a normalized path by binary search over the path index.
///
/// The path is tried as-is in the content namespaces first (new-scheme
/// archives store `C/<path>`, and paths such as `I/O` are real article
/// names), then as a namespace-prefixed old-scheme path.
fn lookup_entry_exact(zim: &Zim, path: &str) -> Option<DirectoryEntry> {
    if path.is_empty() {
        return None;
    }
    for namespace in ZIM_CONTENT_NAMESPACES {
        if let Ok(Some(entry)) = zim.get_by_path(namespace, path) {
            return Some(entry);
        }
    }
    if let Some((namespace, rest)) = split_namespace_prefix(path) {
        if let Ok(Some(entry)) = zim.get_by_path(namespace, rest) {
            return Some(entry);
        }
    }
    None
}

/// Find an article by exact title using the title-ordered article listing
/// (format 6.1+). Returns `None` when the archive has no such listing.
fn lookup_entry_by_title(zim: &Zim, title: &str) -> Option<DirectoryEntry> {
    let listing = zim.article_list_by_title().ok()??;
    let len = listing.len().ok()?;
    let title_at = |pos: usize| -> Option<DirectoryEntry> {
        let idx = listing.get(pos).ok()??;
        zim.get_by_url_index(idx).ok()
    };
    let display = |entry: &DirectoryEntry| -> String {
        if entry.title.is_empty() {
            entry.url.clone()
        } else {
            entry.title.clone()
        }
    };
    let start = crate::ai::retrieval::lower_bound(len, |pos| {
        title_at(pos).is_some_and(|entry| display(&entry).as_str() < title)
    });
    let entry = title_at(start)?;
    (display(&entry) == title).then_some(entry)
}

fn find_entry_by_path_flexible(zim: &Zim, path: &str) -> Option<DirectoryEntry> {
    let variants = path_lookup_variants(path);
    if variants.is_empty() {
        return None;
    }

    let direct = variants
        .iter()
        .find_map(|candidate| lookup_entry_exact(zim, candidate))
        .or_else(|| {
            variants
                .iter()
                .find_map(|candidate| lookup_entry_by_title(zim, candidate))
        })
        .or_else(|| {
            if !allows_linear_scan(zim) {
                return None;
            }
            zim.iterate_by_urls().filter_map(Result::ok).find(|entry| {
                let entry_url = normalize_zim_url(&entry.url);
                let entry_title = normalize_zim_url(&entry.title);
                variants
                    .iter()
                    .any(|candidate| entry_url == *candidate || entry_title == *candidate)
            })
        })?;

    resolve_redirect(zim, direct, 0).ok()
}

/// Lookup candidates for a requested path: every percent-decoding level of
/// it (archives store some names percent-encoded, e.g. `Foo%2C_Bar.jpg`, which
/// HTML then references as `Foo%252C_Bar.jpg`), each also with underscores
/// and spaces swapped. The least-decoded form comes first.
fn path_lookup_variants(path: &str) -> Vec<String> {
    let mut variants: Vec<String> = Vec::new();
    for level in crate::library::zim_url_decode_levels(path) {
        for candidate in [level.clone(), level.replace('_', " "), level.replace(' ', "_")] {
            if !candidate.is_empty() && !variants.contains(&candidate) {
                variants.push(candidate);
            }
        }
    }
    variants
}

fn content_path_lookup_variants(path: &str) -> Vec<String> {
    let normalized = normalize_zim_url(path);
    if normalized.is_empty() {
        return Vec::new();
    }

    let mut variants = path_lookup_variants(path);

    if normalized.starts_with("_assets_/") {
        let parts: Vec<&str> = normalized.split('/').collect();
        if parts.len() > 2 {
            let without_hash = format!("_assets_/{}", parts[2..].join("/"));
            variants.push(without_hash);

            if let Some(last) = parts.last() {
                variants.push(format!("I/{}", last));
            }
        }
    }

    let mut unique = Vec::with_capacity(variants.len());
    for candidate in variants {
        if !unique.contains(&candidate) {
            unique.push(candidate);
        }
    }
    unique
}

fn find_any_entry_by_path(zim: &Zim, path: &str) -> Option<DirectoryEntry> {
    let direct = lookup_entry_exact(zim, path)?;
    resolve_redirect(zim, direct, 0).ok()
}

fn find_any_entry_by_basename(zim: &Zim, filename: &str) -> Option<DirectoryEntry> {
    let needle = normalize_zim_url(filename);
    if needle.is_empty() || !allows_linear_scan(zim) {
        return None;
    }

    let direct = zim.iterate_by_urls().filter_map(Result::ok).find(|entry| {
        let url = normalize_zim_url(&entry.url);
        let title = normalize_zim_url(&entry.title);
        url.rsplit('/').next().is_some_and(|name| name == needle)
            || title.rsplit('/').next().is_some_and(|name| name == needle)
    })?;

    resolve_redirect(zim, direct, 0).ok()
}

pub(crate) fn is_searchable_article_entry(entry: &DirectoryEntry) -> bool {
    if matches!(entry.namespace, Namespace::Articles) {
        return true;
    }

    matches!(
        &entry.mime_type,
        MimeType::Type(value)
            if value.starts_with("text/html") || value.starts_with("application/xhtml+xml")
    )
}

fn resolve_redirect(
    zim: &Zim,
    entry: DirectoryEntry,
    _depth: usize,
) -> zim::Result<DirectoryEntry> {
    zim.resolve(entry)
}

fn resolve_entry_bytes(
    zim: &Zim,
    entry: &DirectoryEntry,
) -> Result<(String, String, String, Vec<u8>), StatusCode> {
    let content = zim
        .entry_content(entry)
        .map_err(|error| {
            error!(
                "Failed to resolve ZIM content handle for {}: {}",
                entry.url, error
            );
            StatusCode::INTERNAL_SERVER_ERROR
        })?
        .ok_or(StatusCode::NOT_FOUND)?;

    let bytes = content.to_vec().map_err(|error| {
        error!(
            "Failed to read ZIM content bytes for {}: {}",
            entry.url, error
        );
        StatusCode::INTERNAL_SERVER_ERROR
    })?;

    let mime_type = match &entry.mime_type {
        MimeType::Type(value) => value.clone(),
        MimeType::Redirect => "text/plain; charset=utf-8".to_string(),
        MimeType::LinkTarget => "application/octet-stream".to_string(),
        MimeType::DeletedEntry => "application/octet-stream".to_string(),
    };

    let title = if entry.title.is_empty() {
        entry.url.clone()
    } else {
        entry.title.clone()
    };

    Ok((normalize_zim_url(&entry.url), title, mime_type, bytes))
}

fn normalize_zim_url(value: &str) -> String {
    crate::library::normalize_zim_url(value)
}

fn resolve_assistant_num_ctx(settings: &AppSettings) -> usize {
    assistant_num_ctx_override(settings).unwrap_or_else(default_assistant_num_ctx)
}

fn assistant_num_ctx_override(settings: &AppSettings) -> Option<usize> {
    let assistant = settings.modules.get("assistant")?.as_object()?;

    if let Some(num_ctx) = assistant.get("num_ctx").and_then(|value| value.as_u64()) {
        return usize::try_from(num_ctx).ok().filter(|value| *value > 0);
    }

    if assistant
        .get("high_ram_context")
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
    {
        return Some(HIGH_RAM_ASSISTANT_NUM_CTX);
    }

    None
}

fn default_assistant_num_ctx() -> usize {
    match detect_total_memory_kib() {
        Some(total_kib) if total_kib > HIGH_RAM_THRESHOLD_KIB => HIGH_RAM_ASSISTANT_NUM_CTX,
        _ => DEFAULT_ASSISTANT_NUM_CTX,
    }
}

pub(crate) fn resolve_download_request_timeout_secs(settings: &AppSettings) -> u64 {
    download_request_timeout_override(settings).unwrap_or(DEFAULT_REQUEST_TIMEOUT_SECS)
}

fn download_request_timeout_override(settings: &AppSettings) -> Option<u64> {
    let downloads = settings.modules.get("downloads")?.as_object()?;
    let timeout = downloads
        .get("request_timeout_seconds")
        .and_then(|value| value.as_u64())?;

    Some(timeout.clamp(MIN_REQUEST_TIMEOUT_SECS, MAX_REQUEST_TIMEOUT_SECS))
}

fn detect_total_memory_kib() -> Option<u64> {
    let raw = std::fs::read_to_string("/proc/meminfo").ok()?;
    parse_total_memory_kib(&raw)
}

fn parse_total_memory_kib(meminfo: &str) -> Option<u64> {
    meminfo.lines().find_map(|line| {
        let rest = line.strip_prefix("MemTotal:")?;
        rest.split_whitespace().next()?.parse::<u64>().ok()
    })
}

/// GET /api/library/books/:filename — Unified book metadata
pub async fn library_book_metadata(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
) -> Result<Json<types::BookMetadata>, StatusCode> {
    let sanitized = sanitize_upload_filename(&filename).ok_or(StatusCode::BAD_REQUEST)?;
    let books_dir = state.config.books_dir();

    let exists = tokio::fs::try_exists(books_dir.join(&sanitized))
        .await
        .map_err(|error| {
            error!("Failed to check book file {}: {}", sanitized, error);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    if !exists {
        return Err(StatusCode::NOT_FOUND);
    }

    let name = sanitized.clone();
    let extracted =
        run_blocking(move || Ok(crate::library::extract_book_metadata(&books_dir, &name))).await?;
    match extracted {
        Ok(metadata) => Ok(Json(metadata)),
        Err(error) => {
            warn!("Failed to extract book metadata for {}: {}", sanitized, error);
            Err(StatusCode::BAD_REQUEST)
        }
    }
}

/// GET /api/library/books/:filename/toc — Unified book table of contents
pub async fn library_book_toc(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
) -> Result<Json<Vec<types::TocEntry>>, StatusCode> {
    let sanitized = sanitize_upload_filename(&filename).ok_or(StatusCode::BAD_REQUEST)?;
    let books_dir = state.config.books_dir();

    let exists = tokio::fs::try_exists(books_dir.join(&sanitized))
        .await
        .map_err(|error| {
            error!("Failed to check book file {}: {}", sanitized, error);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    if !exists {
        return Err(StatusCode::NOT_FOUND);
    }

    let name = sanitized.clone();
    let extracted = run_blocking(move || Ok(crate::library::extract_toc(&books_dir, &name))).await?;
    match extracted {
        Ok(toc) => Ok(Json(toc)),
        Err(error) => {
            warn!("Failed to extract TOC for {}: {}", sanitized, error);
            Err(StatusCode::BAD_REQUEST)
        }
    }
}

/// GET /api/library/books/:filename/search?q=...&limit=20 — Unified book search
pub async fn library_book_search(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
    Query(query): Query<LibrarySearchQuery>,
) -> Result<Json<types::BookSearchResponse>, StatusCode> {
    let sanitized = sanitize_upload_filename(&filename).ok_or(StatusCode::BAD_REQUEST)?;
    let books_dir = state.config.books_dir();

    let exists = tokio::fs::try_exists(books_dir.join(&sanitized))
        .await
        .map_err(|error| {
            error!("Failed to check book file {}: {}", sanitized, error);
            StatusCode::INTERNAL_SERVER_ERROR
        })?;

    if !exists {
        return Err(StatusCode::NOT_FOUND);
    }

    let limit = query.limit.unwrap_or(20).clamp(1, 100);

    let name = sanitized.clone();
    let needle = query.q;
    let searched =
        run_blocking(move || Ok(crate::library::search_book(&books_dir, &name, &needle, limit))).await?;
    match searched {
        Ok(response) => Ok(Json(response)),
        Err(error) => {
            warn!("Failed to search book {}: {}", sanitized, error);
            Err(StatusCode::BAD_REQUEST)
        }
    }
}

#[derive(Deserialize)]
pub struct LibrarySearchQuery {
    pub q: String,
    #[serde(default)]
    pub limit: Option<usize>,
}

// --- Tools: AES (CBC, ECB, GCM) with configurable key type and bits ---

#[derive(Deserialize)]
pub struct ToolsAesRequest {
    pub mode: String,        // "encrypt" or "decrypt"
    pub key_type: String,    // "password" or "raw"
    pub key_source: String,  // password string or hex key
    pub bits: u32,           // 128, 192, or 256
    pub cipher_mode: String, // "cbc", "ecb", or "gcm"
    pub text: String,        // plaintext or hex ciphertext
}

#[derive(Serialize)]
pub struct ToolsAesResponse {
    pub result: String,
}

/// PKCS7-pad buf to a multiple of 16 bytes.
/// Returns the number of bytes that contain valid data.
fn pkcs7_pad(buf: &mut [u8; 4096], len: usize) -> usize {
    let pad_len = 16 - (len % 16);
    let padded = len + pad_len;
    for i in len..padded {
        buf[i] = pad_len as u8;
    }
    padded
}

/// PKCS7-unpad a buffer that is a multiple of 16 bytes.
/// Returns the unpadded length, or None if padding is invalid.
fn pkcs7_unpad(buf: &[u8]) -> Option<usize> {
    if buf.is_empty() || buf.len() % 16 != 0 {
        return None;
    }
    let pad_len = *buf.last()? as usize;
    if pad_len == 0 || pad_len > 16 || pad_len > buf.len() {
        return None;
    }
    let start = buf.len() - pad_len;
    for &b in &buf[start..] {
        if b as usize != pad_len {
            return None;
        }
    }
    Some(buf.len() - pad_len)
}

/// POST /api/tools/aes — AES encrypt/decrypt with configurable key type, bits, and mode
pub async fn tools_aes(
    Json(req): Json<ToolsAesRequest>,
) -> Result<Json<ToolsAesResponse>, (StatusCode, Json<ErrorMessageResponse>)> {
    use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
    use ring::pbkdf2;
    use ring::rand::{SecureRandom, SystemRandom};
    use std::num::NonZeroU32;

    const SALT_LEN: usize = 16;
    const IV_LEN: usize = 16;   // CBC IV
    const NONCE_LEN: usize = 12; // GCM nonce
    const PBKDF2_ITERATIONS: u32 = 100_000;

    // Validate bits
    let key_byte_len = match req.bits {
        128 => 16,
        192 => 24,
        256 => 32,
        _ => return Err((StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
            message: "Bits must be 128, 192, or 256".to_string(),
        }))),
    };

    // Validate cipher_mode
    if !matches!(req.cipher_mode.as_str(), "cbc" | "ecb" | "gcm") {
        return Err((StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
            message: "cipher_mode must be 'cbc', 'ecb', or 'gcm'".to_string(),
        })));
    }

    // GCM only supports 256-bit via ring
    if req.cipher_mode == "gcm" && req.bits != 256 {
        return Err((StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
            message: "GCM mode only supports 256-bit keys".to_string(),
        })));
    }

    let rng = SystemRandom::new();

    /// Derive or parse the key, returning (key_bytes, optional_salt_prefix)
    fn resolve_key(
        key_type: &str,
        key_source: &str,
        key_byte_len: usize,
        rng: &SystemRandom,
    ) -> Result<(Vec<u8>, Vec<u8>), (StatusCode, Json<ErrorMessageResponse>)> {
        match key_type {
            "password" => {
                let mut salt = [0u8; SALT_LEN];
                rng.fill(&mut salt).map_err(|_| {
                    (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                        message: "Failed to generate random salt".to_string(),
                    }))
                })?;
                let mut key = vec![0u8; key_byte_len];
                pbkdf2::derive(
                    pbkdf2::PBKDF2_HMAC_SHA256,
                    NonZeroU32::new(PBKDF2_ITERATIONS).unwrap(),
                    &salt,
                    key_source.as_bytes(),
                    &mut key,
                );
                Ok((key, salt.to_vec()))
            }
            "raw" => {
                let key = hex::decode(key_source).map_err(|_| {
                    (StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                        message: "Invalid hex key".to_string(),
                    }))
                })?;
                if key.len() != key_byte_len {
                    return Err((StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                        message: format!("Raw key must be {} hex chars ({} bytes)", key_byte_len * 2, key_byte_len),
                    })));
                }
                Ok((key, Vec::new()))
            }
            _ => Err((StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                message: "key_type must be 'password' or 'raw'".to_string(),
            }))),
        }
    }

    match req.mode.as_str() {
        "encrypt" => {
            let (key_bytes, salt_prefix) = resolve_key(&req.key_type, &req.key_source, key_byte_len, &rng)?;

            let result = match req.cipher_mode.as_str() {
                "cbc" => {
                    // Generate random IV
                    let mut iv = [0u8; IV_LEN];
                    rng.fill(&mut iv).map_err(|_| {
                        (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                            message: "Failed to generate IV".to_string(),
                        }))
                    })?;

                    // Pad plaintext
                    let plaintext = req.text.as_bytes();
                    let mut buf = [0u8; 4096];
                    if plaintext.len() > 4000 {
                        return Err((StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                            message: "Plaintext too long (max 4000 bytes)".to_string(),
                        })));
                    }
                    buf[..plaintext.len()].copy_from_slice(plaintext);
                    let padded_len = pkcs7_pad(&mut buf, plaintext.len());

                    // Encrypt using the appropriate AES key size
                    let ct = cbc_encrypt(&key_bytes, &iv, &buf[..padded_len])?;

                    // Output: hex(salt_prefix) + hex(iv) + hex(ct)
                    hex::encode(&salt_prefix) + &hex::encode(iv) + &hex::encode(ct)
                }
                "ecb" => {
                    // Pad plaintext
                    let plaintext = req.text.as_bytes();
                    let mut buf = [0u8; 4096];
                    if plaintext.len() > 4000 {
                        return Err((StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                            message: "Plaintext too long (max 4000 bytes)".to_string(),
                        })));
                    }
                    buf[..plaintext.len()].copy_from_slice(plaintext);
                    let padded_len = pkcs7_pad(&mut buf, plaintext.len());

                    // Encrypt block by block
                    let ct = ecb_encrypt(&key_bytes, &buf[..padded_len])?;

                    // Output: hex(salt_prefix) + hex(ct) (no IV)
                    hex::encode(&salt_prefix) + &hex::encode(ct)
                }
                "gcm" => {
                    // GCM is only supported for 256-bit via ring
                    let unbound_key = UnboundKey::new(&AES_256_GCM, &key_bytes).map_err(|_| {
                        (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                            message: "Failed to create encryption key".to_string(),
                        }))
                    })?;
                    let key = LessSafeKey::new(unbound_key);

                    // Generate random nonce
                    let mut nonce_bytes = [0u8; NONCE_LEN];
                    rng.fill(&mut nonce_bytes).map_err(|_| {
                        (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                            message: "Failed to generate nonce".to_string(),
                        }))
                    })?;
                    let nonce = Nonce::assume_unique_for_key(nonce_bytes);

                    // Encrypt
                    let mut plaintext = req.text.as_bytes().to_vec();
                    key.seal_in_place_append_tag(nonce, Aad::empty(), &mut plaintext).map_err(|_| {
                        (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                            message: "Encryption failed".to_string(),
                        }))
                    })?;

                    // Output: hex(salt_prefix) + hex(nonce) + hex(ct)
                    hex::encode(&salt_prefix) + &hex::encode(nonce_bytes) + &hex::encode(plaintext)
                }
                _ => unreachable!(),
            };

            Ok(Json(ToolsAesResponse { result }))
        }
        "decrypt" => {
            let bytes = hex::decode(&req.text).map_err(|_| {
                (StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                    message: "Invalid hex input".to_string(),
                }))
            })?;

            let (key_bytes, payload) = match req.key_type.as_str() {
                "password" => {
                    if bytes.len() < SALT_LEN {
                        return Err((StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                            message: "Input too short: expected salt + payload".to_string(),
                        })));
                    }
                    let salt = &bytes[..SALT_LEN];
                    let mut key = vec![0u8; key_byte_len];
                    pbkdf2::derive(
                        pbkdf2::PBKDF2_HMAC_SHA256,
                        NonZeroU32::new(PBKDF2_ITERATIONS).unwrap(),
                        salt,
                        req.key_source.as_bytes(),
                        &mut key,
                    );
                    (key, &bytes[SALT_LEN..])
                }
                "raw" => {
                    let key = hex::decode(&req.key_source).map_err(|_| {
                        (StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                            message: "Invalid hex key".to_string(),
                        }))
                    })?;
                    if key.len() != key_byte_len {
                        return Err((StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                            message: format!("Raw key must be {} hex chars ({} bytes)", key_byte_len * 2, key_byte_len),
                        })));
                    }
                    (key, &bytes[..])
                }
                _ => return Err((StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                    message: "key_type must be 'password' or 'raw'".to_string(),
                }))),
            };

            let result = match req.cipher_mode.as_str() {
                "cbc" => {
                    if payload.len() < IV_LEN {
                        return Err((StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                            message: "Ciphertext too short: missing IV".to_string(),
                        })));
                    }
                    let iv = &payload[..IV_LEN];
                    let ct = &payload[IV_LEN..];

                    let plaintext = cbc_decrypt(&key_bytes, iv, ct)?;
                    String::from_utf8(plaintext).map_err(|_| {
                        (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                            message: "Decrypted data is not valid UTF-8".to_string(),
                        }))
                    })?
                }
                "ecb" => {
                    if payload.is_empty() {
                        return Err((StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                            message: "Ciphertext is empty".to_string(),
                        })));
                    }

                    let plaintext = ecb_decrypt(&key_bytes, payload)?;
                    String::from_utf8(plaintext).map_err(|_| {
                        (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                            message: "Decrypted data is not valid UTF-8".to_string(),
                        }))
                    })?
                }
                "gcm" => {
                    if payload.len() < NONCE_LEN {
                        return Err((StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                            message: "Ciphertext too short: missing nonce".to_string(),
                        })));
                    }
                    let nonce_bytes: [u8; NONCE_LEN] = {
                        let arr = &payload[..NONCE_LEN];
                        arr.try_into().unwrap()
                    };
                    let ct = &payload[NONCE_LEN..];

                    let unbound_key = UnboundKey::new(&AES_256_GCM, &key_bytes).map_err(|_| {
                        (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                            message: "Failed to create decryption key".to_string(),
                        }))
                    })?;
                    let key = LessSafeKey::new(unbound_key);

                    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
                    let mut ct_vec = ct.to_vec();
                    let plaintext_slice = key.open_in_place(nonce, Aad::empty(), &mut ct_vec).map_err(|_| {
                        (StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                            message: "Decryption failed. Check your password and ciphertext.".to_string(),
                        }))
                    })?;

                    String::from_utf8(plaintext_slice.to_vec()).map_err(|_| {
                        (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                            message: "Decrypted data is not valid UTF-8".to_string(),
                        }))
                    })?
                }
                _ => unreachable!(),
            };

            Ok(Json(ToolsAesResponse { result }))
        }
        _ => Err((StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
            message: "Mode must be 'encrypt' or 'decrypt'".to_string(),
        }))),
    }
}

/// Helper: CBC encrypt with the appropriate AES key size.
fn cbc_encrypt(key_bytes: &[u8], iv: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, (StatusCode, Json<ErrorMessageResponse>)> {
    use aes::cipher::{KeyIvInit, BlockEncryptMut};
    use aes::cipher::block_padding::Pkcs7;

    let ct = match key_bytes.len() {
        16 => {
            use aes::Aes128;
            let cipher = cbc::Encryptor::<Aes128>::new_from_slices(key_bytes, iv).map_err(|_| {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                    message: "Invalid CBC key/IV length".to_string(),
                }))
            })?;
            let mut buf = plaintext.to_vec();
            buf.extend_from_slice(&[0u8; 32]); // room for padding
            let pos = cipher.encrypt_padded_mut::<Pkcs7>(&mut buf, plaintext.len()).map_err(|_| {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                    message: "CBC encryption padding failed".to_string(),
                }))
            })?;
            pos.to_vec()
        }
        24 => {
            use aes::Aes192;
            let cipher = cbc::Encryptor::<Aes192>::new_from_slices(key_bytes, iv).map_err(|_| {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                    message: "Invalid CBC key/IV length".to_string(),
                }))
            })?;
            let mut buf = plaintext.to_vec();
            buf.extend_from_slice(&[0u8; 32]);
            let pos = cipher.encrypt_padded_mut::<Pkcs7>(&mut buf, plaintext.len()).map_err(|_| {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                    message: "CBC encryption padding failed".to_string(),
                }))
            })?;
            pos.to_vec()
        }
        32 => {
            use aes::Aes256;
            let cipher = cbc::Encryptor::<Aes256>::new_from_slices(key_bytes, iv).map_err(|_| {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                    message: "Invalid CBC key/IV length".to_string(),
                }))
            })?;
            let mut buf = plaintext.to_vec();
            buf.extend_from_slice(&[0u8; 32]);
            let pos = cipher.encrypt_padded_mut::<Pkcs7>(&mut buf, plaintext.len()).map_err(|_| {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                    message: "CBC encryption padding failed".to_string(),
                }))
            })?;
            pos.to_vec()
        }
        _ => return Err((StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
            message: "Invalid key length".to_string(),
        }))),
    };
    Ok(ct)
}

/// Helper: CBC decrypt with the appropriate AES key size.
fn cbc_decrypt(key_bytes: &[u8], iv: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, (StatusCode, Json<ErrorMessageResponse>)> {
    use aes::cipher::{KeyIvInit, BlockDecryptMut};
    use aes::cipher::block_padding::Pkcs7;

    let plaintext = match key_bytes.len() {
        16 => {
            use aes::Aes128;
            let cipher = cbc::Decryptor::<Aes128>::new_from_slices(key_bytes, iv).map_err(|_| {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                    message: "Invalid CBC key/IV length".to_string(),
                }))
            })?;
            let mut buf = ciphertext.to_vec();
            let pt = cipher.decrypt_padded_mut::<Pkcs7>(&mut buf).map_err(|_| {
                (StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                    message: "Decryption failed. Check key, IV, or ciphertext.".to_string(),
                }))
            })?;
            pt.to_vec()
        }
        24 => {
            use aes::Aes192;
            let cipher = cbc::Decryptor::<Aes192>::new_from_slices(key_bytes, iv).map_err(|_| {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                    message: "Invalid CBC key/IV length".to_string(),
                }))
            })?;
            let mut buf = ciphertext.to_vec();
            let pt = cipher.decrypt_padded_mut::<Pkcs7>(&mut buf).map_err(|_| {
                (StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                    message: "Decryption failed. Check key, IV, or ciphertext.".to_string(),
                }))
            })?;
            pt.to_vec()
        }
        32 => {
            use aes::Aes256;
            let cipher = cbc::Decryptor::<Aes256>::new_from_slices(key_bytes, iv).map_err(|_| {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                    message: "Invalid CBC key/IV length".to_string(),
                }))
            })?;
            let mut buf = ciphertext.to_vec();
            let pt = cipher.decrypt_padded_mut::<Pkcs7>(&mut buf).map_err(|_| {
                (StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
                    message: "Decryption failed. Check key, IV, or ciphertext.".to_string(),
                }))
            })?;
            pt.to_vec()
        }
        _ => return Err((StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
            message: "Invalid key length".to_string(),
        }))),
    };
    Ok(plaintext)
}

/// Helper: ECB encrypt with the appropriate AES key size.
/// Each 16-byte block is encrypted independently.
fn ecb_encrypt(key_bytes: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, (StatusCode, Json<ErrorMessageResponse>)> {
    use aes::cipher::{BlockEncrypt, KeyInit};
    use aes::cipher::generic_array::GenericArray;

    let ct: Vec<u8> = match key_bytes.len() {
        16 => {
            use aes::Aes128;
            let cipher = Aes128::new_from_slice(key_bytes).map_err(|_| {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                    message: "Invalid ECB key length".to_string(),
                }))
            })?;
            plaintext.chunks(16).flat_map(|block| {
                let mut ga = GenericArray::clone_from_slice(block);
                cipher.encrypt_block(&mut ga);
                ga.to_vec()
            }).collect()
        }
        24 => {
            use aes::Aes192;
            let cipher = Aes192::new_from_slice(key_bytes).map_err(|_| {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                    message: "Invalid ECB key length".to_string(),
                }))
            })?;
            plaintext.chunks(16).flat_map(|block| {
                let mut ga = GenericArray::clone_from_slice(block);
                cipher.encrypt_block(&mut ga);
                ga.to_vec()
            }).collect()
        }
        32 => {
            use aes::Aes256;
            let cipher = Aes256::new_from_slice(key_bytes).map_err(|_| {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                    message: "Invalid ECB key length".to_string(),
                }))
            })?;
            plaintext.chunks(16).flat_map(|block| {
                let mut ga = GenericArray::clone_from_slice(block);
                cipher.encrypt_block(&mut ga);
                ga.to_vec()
            }).collect()
        }
        _ => return Err((StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
            message: "Invalid key length".to_string(),
        }))),
    };
    Ok(ct)
}

/// Helper: ECB decrypt with the appropriate AES key size.
fn ecb_decrypt(key_bytes: &[u8], ciphertext: &[u8]) -> Result<Vec<u8>, (StatusCode, Json<ErrorMessageResponse>)> {
    use aes::cipher::{BlockDecrypt, KeyInit};
    use aes::cipher::generic_array::GenericArray;

    if ciphertext.is_empty() || ciphertext.len() % 16 != 0 {
        return Err((StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
            message: "ECB ciphertext must be a non-empty multiple of 16 bytes".to_string(),
        })));
    }

    let mut decrypted: Vec<u8> = match key_bytes.len() {
        16 => {
            use aes::Aes128;
            let cipher = Aes128::new_from_slice(key_bytes).map_err(|_| {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                    message: "Invalid ECB key length".to_string(),
                }))
            })?;
            ciphertext.chunks(16).flat_map(|block| {
                let mut ga = GenericArray::clone_from_slice(block);
                cipher.decrypt_block(&mut ga);
                ga.to_vec()
            }).collect()
        }
        24 => {
            use aes::Aes192;
            let cipher = Aes192::new_from_slice(key_bytes).map_err(|_| {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                    message: "Invalid ECB key length".to_string(),
                }))
            })?;
            ciphertext.chunks(16).flat_map(|block| {
                let mut ga = GenericArray::clone_from_slice(block);
                cipher.decrypt_block(&mut ga);
                ga.to_vec()
            }).collect()
        }
        32 => {
            use aes::Aes256;
            let cipher = Aes256::new_from_slice(key_bytes).map_err(|_| {
                (StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
                    message: "Invalid ECB key length".to_string(),
                }))
            })?;
            ciphertext.chunks(16).flat_map(|block| {
                let mut ga = GenericArray::clone_from_slice(block);
                cipher.decrypt_block(&mut ga);
                ga.to_vec()
            }).collect()
        }
        _ => return Err((StatusCode::INTERNAL_SERVER_ERROR, Json(ErrorMessageResponse {
            message: "Invalid key length".to_string(),
        }))),
    };

    // Remove PKCS7 padding
    let unpadded_len = pkcs7_unpad(&decrypted).ok_or_else(|| {
        (StatusCode::BAD_REQUEST, Json(ErrorMessageResponse {
            message: "Invalid PKCS7 padding in decrypted data".to_string(),
        }))
    })?;
    decrypted.truncate(unpadded_len);

    Ok(decrypted)
}

// --- Tools: Hash / Checksum ---

#[derive(Deserialize)]
pub struct ToolsHashRequest {
    pub algo: String, // "sha256", "sha512", "sha1", "md5"
    pub text: String,
}

#[derive(Serialize)]
pub struct ToolsHashResponse {
    pub result: String,
}

/// POST /api/tools/hash — Hash text using SHA-256, SHA-512, SHA-1, or MD5
pub async fn tools_hash(
    Json(req): Json<ToolsHashRequest>,
) -> Json<ToolsHashResponse> {
    let result = match req.algo.as_str() {
        "sha256" => {
            let digest = ring::digest::digest(&ring::digest::SHA256, req.text.as_bytes());
            hex::encode(digest.as_ref())
        }
        "sha512" => {
            let digest = ring::digest::digest(&ring::digest::SHA512, req.text.as_bytes());
            hex::encode(digest.as_ref())
        }
        "sha1" => {
            let digest = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, req.text.as_bytes());
            hex::encode(digest.as_ref())
        }
        "md5" => {
            use md5::Md5;
            use digest::Digest;
            let mut hasher = Md5::new();
            hasher.update(req.text.as_bytes());
            let digest = hasher.finalize();
            hex::encode(digest)
        }
        _ => {
            // Default to SHA-256 for unknown algorithms
            let digest = ring::digest::digest(&ring::digest::SHA256, req.text.as_bytes());
            hex::encode(digest.as_ref())
        }
    };

    Json(ToolsHashResponse { result })
}

#[cfg(test)]
mod tests {
    use super::{
        assistant_num_ctx_override, attachment_content_disposition, is_non_spa_path, parse_total_memory_kib, reader_format_from_filename,
        resolve_assistant_num_ctx, resolve_download_request_timeout_secs, sanitize_upload_filename,
        validate_upload_magic, DEFAULT_ASSISTANT_NUM_CTX, DEFAULT_REQUEST_TIMEOUT_SECS,
        HIGH_RAM_ASSISTANT_NUM_CTX,
    };
    use serde_json::json;
    use std::collections::HashMap;
    use types::{AppSettings, ContentType};

    mod zim_lookup {
        use super::super::{
            find_any_entry_by_path, find_entry_by_path_flexible, path_lookup_variants,
            resolve_main_entry, search_zim_title_prefix, split_namespace_prefix,
        };
        use crate::test_zim::{write_zim, TestArticle, TestRedirect};
        use zim::{Namespace, Zim};

        fn archive(name: &str) -> (std::path::PathBuf, Zim) {
            let dir = std::env::temp_dir().join(format!("fyr-zim-lookup-{}-{}", name, uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("wiki.zim");
            write_zim(
                &path,
                &[
                    TestArticle::new("Sverige", "Sverige", "<p>Sverige</p>"),
                    TestArticle::new("Svenska_Akademien", "Svenska Akademien", "<p>SA</p>"),
                    // mwoffliner keeps some media names percent-encoded.
                    TestArticle::new("Al_Gore%2C_portrait.jpg", "Al_Gore%2C_portrait.jpg", "jpg"),
                    TestArticle::new("I/O", "I/O", "<p>io</p>"),
                ],
                &[TestRedirect::new("Konungariket_Sverige", "Konungariket Sverige", "Sverige")],
            );
            let zim = Zim::new(&path).unwrap();
            (dir, zim)
        }

        #[test]
        fn variants_keep_every_decoding_level_least_decoded_first() {
            let variants = path_lookup_variants("/Al_Gore%252C_portrait.jpg?x=1#top");
            assert_eq!(variants[0], "Al_Gore%252C_portrait.jpg");
            assert!(variants.contains(&"Al_Gore%2C_portrait.jpg".to_string()));
            assert!(variants.contains(&"Al_Gore,_portrait.jpg".to_string()));
            assert!(path_lookup_variants("").is_empty());
        }

        #[test]
        fn namespace_prefix_is_split_only_for_single_byte_namespaces() {
            assert_eq!(split_namespace_prefix("-/s/style.css"), Some((Namespace::Layout, "s/style.css")));
            assert_eq!(split_namespace_prefix("A/Foo"), Some((Namespace::Articles, "Foo")));
            assert_eq!(split_namespace_prefix("Ab/Foo"), None);
            assert_eq!(split_namespace_prefix("Z/Foo"), None);
        }

        #[test]
        fn finds_entries_by_path_title_redirect_and_encoded_name() {
            let (dir, zim) = archive("find");
            let url = |entry: Option<zim::DirectoryEntry>| entry.map(|e| e.url);

            assert_eq!(url(find_entry_by_path_flexible(&zim, "Sverige")), Some("Sverige".into()));
            assert_eq!(url(find_entry_by_path_flexible(&zim, "Svenska Akademien")), Some("Svenska_Akademien".into()));
            assert_eq!(url(find_entry_by_path_flexible(&zim, "Konungariket_Sverige")), Some("Sverige".into()));
            assert_eq!(url(find_entry_by_path_flexible(&zim, "I/O")), Some("I/O".into()));
            assert_eq!(url(find_entry_by_path_flexible(&zim, "Saknas")), None);

            let found = path_lookup_variants("Al_Gore%252C_portrait.jpg")
                .into_iter()
                .find_map(|candidate| find_any_entry_by_path(&zim, &candidate));
            assert_eq!(url(found), Some("Al_Gore%2C_portrait.jpg".into()));
            assert_eq!(url(find_any_entry_by_path(&zim, "C/Sverige")), Some("Sverige".into()));

            assert!(resolve_main_entry(&zim).is_some());
            std::fs::remove_dir_all(dir).ok();
        }

        #[test]
        fn title_prefix_search_capitalizes_and_resolves_redirects() {
            let (dir, zim) = archive("search");
            let results = search_zim_title_prefix(&zim, "sve", 10);
            let titles: Vec<&str> = results.iter().map(|item| item.title.as_str()).collect();
            assert_eq!(titles, vec!["Svenska Akademien", "Sverige"]);

            let via_redirect = search_zim_title_prefix(&zim, "Konungariket", 10);
            assert_eq!(via_redirect.len(), 1);
            assert_eq!(via_redirect[0].path, "Sverige");
            std::fs::remove_dir_all(dir).ok();
        }
    }

    #[test]
    fn attachment_disposition_escapes_unsafe_and_non_ascii_names() {
        let header = attachment_content_disposition("kartor \"norr\";å.pmtiles");
        assert_eq!(
            header.to_str().expect("ascii header"),
            "attachment; filename=\"kartor _norr___.pmtiles\"; filename*=UTF-8''kartor%20%22norr%22%3B%C3%A5.pmtiles"
        );
    }

    #[test]
    fn non_spa_paths_cover_api_and_data_prefixes_only() {
        assert!(is_non_spa_path("/api"));
        assert!(is_non_spa_path("/api/unknown"));
        assert!(is_non_spa_path("/data/settings.json"));
        assert!(!is_non_spa_path("/"));
        assert!(!is_non_spa_path("/maps"));
        assert!(!is_non_spa_path("/database-guide"));
    }

    #[test]
    fn detects_supported_reader_formats() {
        assert_eq!(reader_format_from_filename("archive.zim"), Some("zim"));
        assert_eq!(reader_format_from_filename("novel.epub"), Some("epub"));
        assert_eq!(reader_format_from_filename("guide.md"), Some("md"));
        assert_eq!(reader_format_from_filename("paper.pdf"), Some("pdf"));
        assert_eq!(reader_format_from_filename("Novel.MOBI"), Some("mobi"));
    }

    #[test]
    fn rejects_unsupported_reader_formats() {
        assert_eq!(reader_format_from_filename("model.gguf"), None);
        assert_eq!(reader_format_from_filename("notes.txt"), None);
        assert_eq!(reader_format_from_filename("no_extension"), None);
    }

    #[test]
    fn sanitizes_filename_to_leaf_component() {
        assert_eq!(
            sanitize_upload_filename("nested/path/atlas.zim"),
            Some("atlas.zim".to_string())
        );
        assert_eq!(sanitize_upload_filename("  "), None);
    }

    #[test]
    fn parses_memtotal_from_proc_meminfo() {
        let meminfo = "MemTotal:       32768000 kB\nMemFree:         1024000 kB\n";
        assert_eq!(parse_total_memory_kib(meminfo), Some(32_768_000));
    }

    #[test]
    fn assistant_num_ctx_override_prefers_explicit_num_ctx() {
        let mut modules = HashMap::new();
        modules.insert(
            "assistant".to_string(),
            json!({
                "num_ctx": 4096,
                "high_ram_context": true
            }),
        );

        let settings = AppSettings {
            location: None,
            modules,
        };

        assert_eq!(assistant_num_ctx_override(&settings), Some(4096));
    }

    #[test]
    fn assistant_num_ctx_override_supports_high_ram_flag() {
        let mut modules = HashMap::new();
        modules.insert(
            "assistant".to_string(),
            json!({
                "high_ram_context": true
            }),
        );

        let settings = AppSettings {
            location: None,
            modules,
        };

        assert_eq!(
            assistant_num_ctx_override(&settings),
            Some(HIGH_RAM_ASSISTANT_NUM_CTX)
        );
    }

    #[test]
    fn resolve_assistant_num_ctx_uses_default_without_override() {
        let settings = AppSettings::default();
        let resolved = resolve_assistant_num_ctx(&settings);
        assert!(resolved == DEFAULT_ASSISTANT_NUM_CTX || resolved == HIGH_RAM_ASSISTANT_NUM_CTX);
    }

    #[test]
    fn resolve_download_timeout_uses_default_without_override() {
        let settings = AppSettings::default();
        assert_eq!(resolve_download_request_timeout_secs(&settings), DEFAULT_REQUEST_TIMEOUT_SECS);
    }

    #[test]
    fn resolve_download_timeout_uses_override() {
        let mut modules = HashMap::new();
        modules.insert(
            "downloads".to_string(),
            json!({
                "request_timeout_seconds": 900
            }),
        );

        let settings = AppSettings {
            location: None,
            modules,
        };

        assert_eq!(resolve_download_request_timeout_secs(&settings), 900);
    }

    #[test]
    fn validate_upload_magic_checks_gguf_for_models() {
        assert!(validate_upload_magic(
            "model.gguf",
            ContentType::Model,
            b"GGUFxxxx"
        ));
        assert!(!validate_upload_magic(
            "model.gguf",
            ContentType::Model,
            b"NOPExxxx"
        ));
    }

    #[test]
    fn validate_upload_magic_checks_pmtiles_and_mbtiles() {
        assert!(validate_upload_magic(
            "atlas.pmtiles",
            ContentType::Map,
            b"PMTiles data"
        ));
        assert!(!validate_upload_magic(
            "atlas.pmtiles",
            ContentType::Map,
            b"NOTILES data"
        ));
        assert!(validate_upload_magic(
            "atlas.mbtiles",
            ContentType::Map,
            b"SQLite format 3\0rest"
        ));
        assert!(!validate_upload_magic(
            "atlas.mbtiles",
            ContentType::Map,
            b"PMTiles data"
        ));
    }

    #[test]
    fn validate_upload_magic_checks_epub_zip_header() {
        assert!(validate_upload_magic(
            "book.epub",
            ContentType::Book,
            &[0x50, 0x4B, 0x03, 0x04, 0x14]
        ));
        assert!(!validate_upload_magic(
            "book.epub",
            ContentType::Book,
            b"NOTZ"
        ));
        assert!(validate_upload_magic(
            "book.pdf",
            ContentType::Book,
            b"NOTPDF"
        ));
    }
}

fn validate_upload_magic(filename: &str, content_type: ContentType, magic: &[u8]) -> bool {
    match content_type {
        ContentType::Model => magic.len() >= 4 && &magic[0..4] == b"GGUF",
        ContentType::Map => {
            let ext = FsPath::new(filename)
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if ext == "mbtiles" {
                // MBTiles are SQLite databases; magic is "SQLite format 3\0"
                magic.len() >= 16 && magic[0..16] == *b"SQLite format 3\0"
            } else {
                magic.len() >= 7 && &magic[0..7] == b"PMTiles"
            }
        }
        ContentType::Book => {
            let ext = FsPath::new(filename)
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();

            if ext == "epub" {
                magic.len() >= 4 && magic[0..4] == [0x50, 0x4B, 0x03, 0x04]
            } else {
                true
            }
        }
        ContentType::Poi | ContentType::Misc => true,
    }
}

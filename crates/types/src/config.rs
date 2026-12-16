//! Configuration management for Fyr

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const CURATED_CONTENT_FILENAME: &str = "curated-content.json";
const DEFAULT_CURATED_CONTENT: &str = include_str!("../../../public/data/curated-content.json");
/// Sidecar in DATA_DIR holding the SHA-256 of the bundled catalog that
/// `curated-content.json` was last seeded from. If the catalog still has that
/// hash it was not edited, so a newer bundled catalog may replace it.
const CURATED_SEED_HASH_FILENAME: &str = ".curated-content.seed-sha256";
/// SHA-256 (with `\r` removed) of every `public/data/curated-content.json`
/// shipped before the seed sidecar existed. Installs seeded by those versions
/// have no sidecar; an unedited copy is recognised by these hashes.
const LEGACY_CURATED_DEFAULT_SHA256: [&str; 10] = [
    "f8542be34f3327706f4373772d34cf53d200b2698d94cc93c9b90d5baf5632c2",
    "5787b1b4f9748713f4ea0730ae0b10bfbd06801661ec2540c85ad51a9ca6e30d",
    "e7cd9cd1eaacd6e96aba81771a391befe7f9db4ec05a5ea0f0839c6cf08504ce",
    "9da3f4b2e1dff07f520965d11973ee061a4f276fbd87d20869b3942ee5cbe5ef",
    "b4e6e58ad224b71510a3378f1dbee530b60ff030686fd15ac2fa9262bc04b6e8",
    "6b06937b752ee5e0c20ee6ef0e099a743426e6578ee5d9407f833b2d4fc1f0d2",
    "31e5df596cbb01c9d74590920eee422bd8ffc726fa12fbee52311b6553706f88",
    "9d1268664baa78f6f00057bcdb3ea9b625ee70b2d0079fd3f965292369749927",
    "81434dbaf6367ebf7b32b935157f1afd42bd83e1f84a5b941d2415739dac6cd3",
    "f89ea4857680f841e508c6d3316f216d1803db66825f1b9bee1fa5f0cedb411a",
];

/// What `sync_curated_content` did with `DATA_DIR/curated-content.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CuratedSync {
    /// The file was missing and has been created from the bundled catalog.
    Seeded,
    /// The file already matches the bundled catalog.
    UpToDate,
    /// The file was an unedited older bundled catalog and has been replaced.
    Updated,
    /// The file was edited locally and a newer bundled catalog exists; the
    /// file is kept. Reported once per bundled catalog version.
    KeptEditedNewerAvailable,
    /// The file was edited locally; nothing new to report.
    KeptEdited,
}

fn catalog_sha256(content: &[u8]) -> String {
    let normalized: Vec<u8> = content.iter().copied().filter(|b| *b != b'\r').collect();
    hex::encode(ring::digest::digest(&ring::digest::SHA256, &normalized).as_ref())
}

fn write_atomic(path: &Path, content: &[u8]) -> Result<()> {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!(".{file_name}.tmp"));
    std::fs::write(&tmp, content)
        .with_context(|| format!("Failed to write {}", tmp.display()))?;
    std::fs::rename(&tmp, path)
        .with_context(|| format!("Failed to replace {}", path.display()))?;
    Ok(())
}

/// Application configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub server: ServerConfig,
    pub data_dir: PathBuf,
    pub auth: AuthConfig,
    pub ai: AiConfig,
    pub messaging: MessagingConfig,
    #[serde(default)]
    pub fulltext: FulltextConfig,
    #[serde(default)]
    pub places: PlacesConfig,
}

/// Place index for vector maps (`DATA_DIR/index/places-*.sqlite`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlacesConfig {
    /// Master switch (`FYR_PLACES`, default on). When off, no place index is
    /// built or queried and the build endpoint answers `409`.
    pub enabled: bool,
    /// Vector maps up to this many MiB are indexed automatically
    /// (`FYR_PLACES_MAX_MAP_MB`, default 4096; `0` = manual only). Larger
    /// maps are indexed only when an admin starts a build.
    pub max_map_mb: u64,
}

impl Default for PlacesConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_map_mb: 4096,
        }
    }
}

/// On-disk full-text index for ZIM archives (`DATA_DIR/index`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FulltextConfig {
    /// Master switch (`FYR_FULLTEXT`, default on). When off, no index is
    /// built or queried and the build endpoints answer `409`.
    pub enabled: bool,
    /// Archives with at most this many articles are indexed automatically
    /// (`FYR_FULLTEXT_MAX_ARTICLES`, default 200 000; `0` = manual only).
    /// Larger archives are indexed only when an admin starts a build.
    pub max_articles: u64,
    /// Indexing pauses while free space on the index volume is below this
    /// many MiB (`FYR_FULLTEXT_MIN_FREE_MB`, default 1024).
    pub min_free_mb: u64,
}

impl Default for FulltextConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_articles: 200_000,
            min_free_mb: 1024,
        }
    }
}

/// Authentication and access-control configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthConfig {
    /// When set, mutating API endpoints require a valid session.
    /// Visitors without a session can only use read-only endpoints.
    pub admin_password: Option<String>,
    /// When true, all mutating endpoints are permanently disabled regardless
    /// of any session state. Takes precedence over `admin_password`.
    pub readonly: bool,
    /// When true (`FYR_GUEST_MESSAGING`), visitors without an admin session
    /// may post messages and create channels even when `admin_password` is
    /// set. Has no effect in read-only mode or in open mode (where everyone
    /// may already post).
    #[serde(default)]
    pub guest_messaging: bool,
}

impl AuthConfig {
    /// Returns true when the system is in any restricted mode (read-only or
    /// password-protected).
    pub fn is_restricted(&self) -> bool {
        self.readonly || self.admin_password.is_some()
    }
}

/// Messages (public board channel + encrypted channels) configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessagingConfig {
    /// Master switch (`FYR_MESSAGING`, default on).
    pub enabled: bool,
    /// Newest messages kept per channel (`FYR_MESSAGES_MAX_PER_CHANNEL`).
    pub max_messages_per_channel: u32,
    /// Maximum age of encrypted-channel messages in days
    /// (`FYR_MESSAGES_MAX_AGE_DAYS`).
    pub max_age_days: u32,
}

impl Default for MessagingConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_messages_per_channel: 1000,
            max_age_days: 90,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    /// Reverse proxies whose `X-Forwarded-For` is honoured for client IPs
    /// (`FYR_TRUSTED_PROXIES`). Empty by default: trust nobody.
    #[serde(default)]
    pub trusted_proxies: crate::proxy::TrustedProxies,
    /// `FYR_TRUSTED_PROXIES` entries that could not be parsed; logged as a
    /// warning at startup.
    #[serde(skip)]
    pub trusted_proxies_rejected: Vec<String>,
    /// Built-in HTTPS (`FYR_TLS`, `FYR_TLS_CERT`/`FYR_TLS_KEY`,
    /// `FYR_TLS_SANS`, `FYR_HTTP_REDIRECT_PORT`). Off by default.
    #[serde(default)]
    pub tls: crate::tls::TlsConfig,
    /// Invalid TLS environment combination; the server refuses to start
    /// with this message (see [`Config::validate`]).
    #[serde(skip)]
    pub tls_error: Option<String>,
}

/// Local AI inference runtime configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiConfig {
    /// Optional operator override for the Candle CPU inference thread pool
    /// size (`FYR_AI_THREADS`). When unset, a container-aware default is
    /// computed at startup from `std::thread::available_parallelism()`.
    pub threads: Option<usize>,
}

impl Config {
    /// Create default configuration
    pub fn default_with_data_dir(data_dir: impl AsRef<Path>) -> Self {
        let data_dir = data_dir.as_ref().to_path_buf();
        Self {
            server: ServerConfig {
                host: "127.0.0.1".to_string(),
                port: 8080,
                trusted_proxies: crate::proxy::TrustedProxies::default(),
                trusted_proxies_rejected: Vec::new(),
                tls: crate::tls::TlsConfig::default(),
                tls_error: None,
            },
            data_dir,
            auth: AuthConfig {
                admin_password: None,
                readonly: false,
                guest_messaging: false,
            },
            ai: AiConfig { threads: None },
            messaging: MessagingConfig::default(),
            fulltext: FulltextConfig::default(),
            places: PlacesConfig::default(),
        }
    }

    /// Get path to maps directory
    pub fn maps_dir(&self) -> PathBuf {
        self.data_dir.join("maps")
    }

    /// Get path to books directory
    pub fn books_dir(&self) -> PathBuf {
        self.data_dir.join("books")
    }

    /// Get path to POI directory
    pub fn poi_dir(&self) -> PathBuf {
        self.data_dir.join("poi")
    }

    /// Get path to downloads directory (inbox)
    pub fn inbox_dir(&self) -> PathBuf {
        self.data_dir.join("inbox")
    }

    /// Get path to local model directory
    pub fn models_dir(&self) -> PathBuf {
        self.data_dir.join("models")
    }

    /// Get path to generic misc directory
    pub fn misc_dir(&self) -> PathBuf {
        self.data_dir.join("misc")
    }

    /// Get path to the messages database. Lives directly in the data
    /// directory, which is never served as a whole (only the public content
    /// folders under `/data/*` are).
    pub fn messages_db_path(&self) -> PathBuf {
        self.data_dir.join("messages.sqlite")
    }

    /// Directory holding the generated self-signed certificate
    /// (`FYR_TLS=self-signed`). Never served over HTTP.
    pub fn tls_dir(&self) -> PathBuf {
        self.data_dir.join("tls")
    }

    /// Reject configuration errors detected while reading the environment
    /// (currently: invalid TLS combinations). Call before serving.
    pub fn validate(&self) -> Result<()> {
        if let Some(error) = &self.server.tls_error {
            anyhow::bail!("Invalid HTTPS configuration: {error}");
        }
        Ok(())
    }

    /// Get path to the full-text index directory. Never served over HTTP
    /// (only maps/, books/ and poi/ are exposed under `/data`).
    pub fn index_dir(&self) -> PathBuf {
        self.data_dir.join("index")
    }

    /// Get path to the curated content catalog
    pub fn curated_content_path(&self) -> PathBuf {
        self.data_dir.join(CURATED_CONTENT_FILENAME)
    }

    /// Initialize data directory structure and seed or update the curated
    /// catalog (see [`Config::sync_curated_content`]).
    pub fn initialize_directories(&self) -> Result<CuratedSync> {
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(self.maps_dir())?;
        std::fs::create_dir_all(self.books_dir())?;
        std::fs::create_dir_all(self.poi_dir())?;
        std::fs::create_dir_all(self.inbox_dir())?;
        std::fs::create_dir_all(self.models_dir())?;
        std::fs::create_dir_all(self.misc_dir())?;

        self.sync_curated_content()
    }

    /// Path of the sidecar recording which bundled catalog was last seeded.
    fn curated_seed_hash_path(&self) -> PathBuf {
        self.data_dir.join(CURATED_SEED_HASH_FILENAME)
    }

    /// Seed `DATA_DIR/curated-content.json`, or replace it with the bundled
    /// catalog when it is an older bundled copy nobody edited. Edited copies
    /// are never overwritten.
    pub fn sync_curated_content(&self) -> Result<CuratedSync> {
        let path = self.curated_content_path();
        let seed_path = self.curated_seed_hash_path();
        let default_hash = catalog_sha256(DEFAULT_CURATED_CONTENT.as_bytes());
        let write_seed = |hash: &str| -> Result<()> { write_atomic(&seed_path, format!("{hash}\n").as_bytes()) };

        let current = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                write_atomic(&path, DEFAULT_CURATED_CONTENT.as_bytes())?;
                write_seed(&default_hash)?;
                return Ok(CuratedSync::Seeded);
            }
            Err(error) => {
                return Err(error).with_context(|| format!("Failed to read {}", path.display()));
            }
        };

        let current_hash = catalog_sha256(&current);
        let seeded_hash = std::fs::read_to_string(&seed_path)
            .ok()
            .map(|raw| raw.trim().to_ascii_lowercase())
            .filter(|raw| !raw.is_empty());

        if current_hash == default_hash {
            if seeded_hash.as_deref() != Some(default_hash.as_str()) {
                write_seed(&default_hash)?;
            }
            return Ok(CuratedSync::UpToDate);
        }

        let unedited = seeded_hash.as_deref() == Some(current_hash.as_str())
            || LEGACY_CURATED_DEFAULT_SHA256.contains(&current_hash.as_str());
        if unedited {
            write_atomic(&path, DEFAULT_CURATED_CONTENT.as_bytes())?;
            write_seed(&default_hash)?;
            return Ok(CuratedSync::Updated);
        }

        if seeded_hash.as_deref() == Some(default_hash.as_str()) {
            return Ok(CuratedSync::KeptEdited);
        }
        // Remember that this bundled catalog was offered, so the notice is
        // logged once per catalog version. The edited file stays different
        // from this hash, so it is never mistaken for an unedited copy.
        write_seed(&default_hash)?;
        Ok(CuratedSync::KeptEditedNewerAvailable)
    }

    /// Verify that runtime data paths are writable.
    pub fn validate_writable(&self) -> Result<()> {
        let probe = self.data_dir.join(".fyr-write-test");

        std::fs::write(&probe, b"fyr").with_context(|| {
            format!(
                "Data directory is not writable: {}",
                self.data_dir.display()
            )
        })?;

        std::fs::remove_file(&probe)
            .with_context(|| format!("Failed to clean write probe file: {}", probe.display()))?;

        Ok(())
    }
}

impl Default for Config {
    fn default() -> Self {
        let data_dir = std::env::var("DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                let public_data = PathBuf::from("./public/data");
                let legacy_data = PathBuf::from("./data");
                if public_data.exists() {
                    public_data
                } else if legacy_data.exists() {
                    legacy_data
                } else {
                    PathBuf::from("./public/data")
                }
            });

        let host = std::env::var("FYR_HOST")
            .or_else(|_| std::env::var("HOST"))
            .unwrap_or_else(|_| "127.0.0.1".to_string());

        let port = std::env::var("FYR_PORT")
            .or_else(|_| std::env::var("PORT"))
            .ok()
            .and_then(|raw| raw.parse::<u16>().ok())
            .unwrap_or(8080);

        let mut config = Self::default_with_data_dir(data_dir);
        config.server.host = host;
        config.server.port = port;
        if let Ok(raw) = std::env::var("FYR_TRUSTED_PROXIES") {
            let (trusted, rejected) = crate::proxy::TrustedProxies::parse(&raw);
            config.server.trusted_proxies = trusted;
            config.server.trusted_proxies_rejected = rejected;
        }
        match crate::tls::TlsConfig::from_lookup(|name| std::env::var(name).ok(), port) {
            Ok(tls) => config.server.tls = tls,
            Err(error) => config.server.tls_error = Some(error),
        }

        let admin_password = std::env::var("FYR_ADMIN_PASSWORD")
            .ok()
            .filter(|s| !s.is_empty());
        let readonly = std::env::var("FYR_READONLY")
            .map(|v| matches!(v.to_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);

        let guest_messaging = env_flag("FYR_GUEST_MESSAGING").unwrap_or(false);

        config.auth = AuthConfig {
            admin_password,
            readonly,
            guest_messaging,
        };

        let defaults = MessagingConfig::default();
        config.messaging = MessagingConfig {
            enabled: env_flag("FYR_MESSAGING").unwrap_or(defaults.enabled),
            max_messages_per_channel: env_u32("FYR_MESSAGES_MAX_PER_CHANNEL")
                .map(|v| v.clamp(10, 100_000))
                .unwrap_or(defaults.max_messages_per_channel),
            max_age_days: env_u32("FYR_MESSAGES_MAX_AGE_DAYS")
                .map(|v| v.clamp(1, 3650))
                .unwrap_or(defaults.max_age_days),
        };

        let ai_threads = std::env::var("FYR_AI_THREADS")
            .ok()
            .and_then(|raw| raw.parse::<usize>().ok())
            .filter(|threads| *threads > 0);
        config.ai = AiConfig { threads: ai_threads };

        let fulltext_defaults = FulltextConfig::default();
        config.fulltext = FulltextConfig {
            enabled: env_flag("FYR_FULLTEXT").unwrap_or(fulltext_defaults.enabled),
            max_articles: env_u64("FYR_FULLTEXT_MAX_ARTICLES").unwrap_or(fulltext_defaults.max_articles),
            min_free_mb: env_u64("FYR_FULLTEXT_MIN_FREE_MB").unwrap_or(fulltext_defaults.min_free_mb),
        };

        let places_defaults = PlacesConfig::default();
        config.places = PlacesConfig {
            enabled: env_flag("FYR_PLACES").unwrap_or(places_defaults.enabled),
            max_map_mb: env_u64("FYR_PLACES_MAX_MAP_MB").unwrap_or(places_defaults.max_map_mb),
        };

        config
    }
}

/// Parse a boolean environment flag (`1|true|yes|on` / `0|false|no|off`).
fn env_flag(name: &str) -> Option<bool> {
    parse_flag(&std::env::var(name).ok()?)
}

fn parse_flag(raw: &str) -> Option<bool> {
    match raw.trim().to_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn env_u32(name: &str) -> Option<u32> {
    std::env::var(name).ok()?.trim().parse::<u32>().ok()
}

fn env_u64(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.trim().parse::<u64>().ok()
}

#[cfg(test)]
mod tests {
    use super::{
        catalog_sha256, parse_flag, Config, CuratedSync, DEFAULT_CURATED_CONTENT,
        LEGACY_CURATED_DEFAULT_SHA256,
    };

    #[test]
    fn parse_flag_accepts_common_spellings() {
        for raw in ["1", "true", "YES", " on "] {
            assert_eq!(parse_flag(raw), Some(true), "{raw}");
        }
        for raw in ["0", "false", "No", "off"] {
            assert_eq!(parse_flag(raw), Some(false), "{raw}");
        }
        assert_eq!(parse_flag("maybe"), None);
    }

    #[test]
    fn tls_is_off_by_default_and_validate_reports_errors() {
        let mut config = Config::default_with_data_dir("/tmp/x");
        assert!(!config.server.tls.is_enabled());
        assert!(config.validate().is_ok());
        assert!(config.tls_dir().ends_with("tls"));
        config.server.tls_error = Some("boom".into());
        let error = config.validate().unwrap_err().to_string();
        assert!(error.contains("HTTPS") && error.contains("boom"), "{error}");
    }

    #[test]
    fn messaging_defaults_are_safe() {
        let config = Config::default_with_data_dir("/tmp/x");
        assert!(config.messaging.enabled);
        assert!(!config.auth.guest_messaging);
        assert_eq!(config.messaging.max_messages_per_channel, 1000);
        assert_eq!(config.messaging.max_age_days, 90);
        assert!(config.messages_db_path().ends_with("messages.sqlite"));
    }

    #[test]
    fn fulltext_defaults_index_moderate_archives_into_a_private_dir() {
        let config = Config::default_with_data_dir("/tmp/x");
        assert!(config.fulltext.enabled);
        assert_eq!(config.fulltext.max_articles, 200_000);
        assert_eq!(config.fulltext.min_free_mb, 1024);
        assert!(config.index_dir().ends_with("index"));
        assert!(config.places.enabled);
        assert_eq!(config.places.max_map_mb, 4096);
        assert_ne!(config.index_dir(), config.books_dir());
    }
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_data_dir() -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time before unix epoch")
            .as_nanos();
        std::env::temp_dir().join(format!("fyr-types-tests-{unique}"))
    }

    #[test]
    fn initialize_directories_seeds_curated_catalog_when_missing() {
        let data_dir = test_data_dir();
        let config = Config::default_with_data_dir(&data_dir);

        config
            .initialize_directories()
            .expect("initialize directories");

        assert!(config.maps_dir().is_dir());
        assert!(config.books_dir().is_dir());
        assert!(config.poi_dir().is_dir());
        assert!(config.inbox_dir().is_dir());
        assert!(config.models_dir().is_dir());
        assert!(config.misc_dir().is_dir());

        let catalog =
            fs::read_to_string(config.curated_content_path()).expect("read curated catalog");
        assert!(catalog.contains("\"schema_version\": 1"));
        assert!(catalog.contains("\"assistant\""));
        assert!(catalog.contains("\"models\""));

        let _ = fs::remove_dir_all(data_dir);
    }

    #[test]
    fn initialize_directories_preserves_existing_curated_catalog() {
        let data_dir = test_data_dir();
        fs::create_dir_all(&data_dir).expect("create test data dir");

        let config = Config::default_with_data_dir(&data_dir);
        let existing = "{\n  \"custom\": true\n}\n";
        fs::write(config.curated_content_path(), existing).expect("write existing catalog");

        config
            .initialize_directories()
            .expect("initialize directories");

        let catalog =
            fs::read_to_string(config.curated_content_path()).expect("read curated catalog");
        assert_eq!(catalog, existing);

        let _ = fs::remove_dir_all(data_dir);
    }

    #[test]
    fn curated_catalog_seed_writes_sidecar() {
        let data_dir = test_data_dir();
        let config = Config::default_with_data_dir(&data_dir);
        assert_eq!(config.initialize_directories().expect("init"), CuratedSync::Seeded);
        let seed = fs::read_to_string(config.curated_seed_hash_path()).expect("read sidecar");
        assert_eq!(seed.trim(), catalog_sha256(DEFAULT_CURATED_CONTENT.as_bytes()));
        assert_eq!(config.sync_curated_content().expect("sync"), CuratedSync::UpToDate);
        let _ = fs::remove_dir_all(data_dir);
    }

    #[test]
    fn unedited_older_seed_is_replaced() {
        let data_dir = test_data_dir();
        fs::create_dir_all(&data_dir).expect("create test data dir");
        let config = Config::default_with_data_dir(&data_dir);
        let old = "{\n  \"schema_version\": 1,\n  \"old\": true\n}\n";
        fs::write(config.curated_content_path(), old).expect("write old catalog");
        fs::write(config.curated_seed_hash_path(), catalog_sha256(old.as_bytes())).expect("write sidecar");

        assert_eq!(config.sync_curated_content().expect("sync"), CuratedSync::Updated);
        let catalog = fs::read_to_string(config.curated_content_path()).expect("read catalog");
        assert_eq!(catalog, DEFAULT_CURATED_CONTENT);
        let _ = fs::remove_dir_all(data_dir);
    }

    #[test]
    fn edited_catalog_is_kept_and_reported_once() {
        let data_dir = test_data_dir();
        fs::create_dir_all(&data_dir).expect("create test data dir");
        let config = Config::default_with_data_dir(&data_dir);
        let old_seed = "{\"old\": true}\n";
        let edited = "{\"old\": true, \"mine\": 1}\n";
        fs::write(config.curated_content_path(), edited).expect("write edited catalog");
        fs::write(config.curated_seed_hash_path(), catalog_sha256(old_seed.as_bytes())).expect("write sidecar");

        assert_eq!(config.sync_curated_content().expect("sync"), CuratedSync::KeptEditedNewerAvailable);
        assert_eq!(config.sync_curated_content().expect("sync"), CuratedSync::KeptEdited);
        let catalog = fs::read_to_string(config.curated_content_path()).expect("read catalog");
        assert_eq!(catalog, edited);
        let _ = fs::remove_dir_all(data_dir);
    }

    #[test]
    fn legacy_seed_without_sidecar_is_replaced() {
        // The catalog shipped up to 1.0.0-beta.2, recognised by its hash only.
        assert!(LEGACY_CURATED_DEFAULT_SHA256
            .iter()
            .all(|hash| hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit())));
        let data_dir = test_data_dir();
        fs::create_dir_all(&data_dir).expect("create test data dir");
        let config = Config::default_with_data_dir(&data_dir);
        let legacy = include_str!("../tests/fixtures/curated-content-legacy.json");
        assert!(LEGACY_CURATED_DEFAULT_SHA256.contains(&catalog_sha256(legacy.as_bytes()).as_str()));
        // A CRLF checkout of the same file counts as the same catalog.
        fs::write(config.curated_content_path(), legacy.replace('\n', "\r\n")).expect("write legacy");

        assert_eq!(config.sync_curated_content().expect("sync"), CuratedSync::Updated);
        let catalog = fs::read_to_string(config.curated_content_path()).expect("read catalog");
        assert_eq!(catalog, DEFAULT_CURATED_CONTENT);
        let _ = fs::remove_dir_all(data_dir);
    }
}

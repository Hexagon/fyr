//! Look up the current edition of catalog content.
//!
//! Kiwix archives and Protomaps builds have dated file names and old
//! editions are removed, so the curated catalog names the *book* or *region*
//! and the address is looked up when the user asks for it.

use crate::manager::normalize_sha256;
use serde::Serialize;
use std::time::Duration;

/// Kiwix's machine-facing catalog host (used by the Kiwix apps).
pub const KIWIX_CATALOG_URL: &str = "https://opds.library.kiwix.org/catalog/v2/entries";
pub const PROTOMAPS_BUILDS_URL: &str = "https://build-metadata.protomaps.dev/builds.json";
pub const PROTOMAPS_BUILD_BASE: &str = "https://build.protomaps.com";

const LOOKUP_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_LOOKUP_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    /// The source could not be reached.
    #[error("could not reach the source: {0}")]
    Unreachable(String),
    /// The source answered, but has no such edition (or not in a form we know).
    #[error("{0}")]
    NotFound(String),
}

/// A concrete file to download.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ResolvedFile {
    pub url: String,
    pub filename: String,
    pub size: u64,
    pub sha256: Option<String>,
}

/// Book names and file prefixes are plain slugs (`wikipedia_sv_all`,
/// `nhs.uk_en_medicines`).
pub fn is_valid_slug(value: &str) -> bool {
    (1..=120).contains(&value.len())
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

async fn get_text(client: &reqwest::Client, url: reqwest::Url) -> Result<String, CatalogError> {
    let unreachable = |error: reqwest::Error| CatalogError::Unreachable(error.to_string());
    let mut response = client
        .get(url)
        .timeout(LOOKUP_TIMEOUT)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(unreachable)?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(unreachable)? {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_LOOKUP_BYTES {
            return Err(CatalogError::NotFound("the catalog answer is too large".into()));
        }
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// Find the newest `<file>_YYYY-MM.zim` of the Kiwix book `name`.
pub async fn resolve_kiwix(client: &reqwest::Client, name: &str, file: &str) -> Result<ResolvedFile, CatalogError> {
    let url = reqwest::Url::parse_with_params(KIWIX_CATALOG_URL, [("name", name), ("count", "50")])
        .map_err(|error| CatalogError::NotFound(error.to_string()))?;
    let feed = get_text(client, url).await?;
    let mut found = newest_zim(&feed, file)
        .ok_or_else(|| CatalogError::NotFound(format!("{file} is not in the Kiwix catalog")))?;

    // The checksum is a bonus: without it the download still works.
    if let Ok(url) = reqwest::Url::parse(&format!("{}.meta4", found.url)) {
        match get_text(client, url).await {
            Ok(metalink) => found.sha256 = metalink_sha256(&metalink),
            Err(error) => tracing::warn!("No checksum for {}: {}", found.filename, error),
        }
    }
    Ok(found)
}

fn newest_zim(feed: &str, file: &str) -> Option<ResolvedFile> {
    let document = roxmltree::Document::parse(feed).ok()?;
    document
        .descendants()
        .filter(|node| node.tag_name().name() == "link" && node.attribute("type") == Some("application/x-zim"))
        .filter_map(|node| {
            let href = node.attribute("href")?;
            let url = reqwest::Url::parse(href.strip_suffix(".meta4").unwrap_or(href)).ok()?;
            let host = url.host_str()?;
            if url.scheme() != "https" || !(host == "kiwix.org" || host.ends_with(".kiwix.org")) {
                return None;
            }
            let filename = url.path_segments()?.next_back()?.to_string();
            let date = filename.strip_prefix(file)?.strip_prefix('_')?.strip_suffix(".zim")?.to_string();
            is_edition(&date).then_some(())?;
            let size = node.attribute("length").and_then(|v| v.parse().ok()).unwrap_or(0);
            Some((date, ResolvedFile { url: url.to_string(), filename, size, sha256: None }))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, file)| file)
}

/// `YYYY-MM`, optionally with the letter Kiwix adds to a second edition.
fn is_edition(date: &str) -> bool {
    let bytes = date.as_bytes();
    matches!(bytes.len(), 7 | 8)
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[4] == b'-'
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7..].iter().all(u8::is_ascii_lowercase)
}

fn metalink_sha256(metalink: &str) -> Option<String> {
    let document = roxmltree::Document::parse(metalink).ok()?;
    let hash = document.descendants().find(|node| {
        // Only the hash of the whole file: `<pieces>` has hashes of its own.
        node.tag_name().name() == "hash"
            && node.attribute("type") == Some("sha-256")
            && node.parent().is_some_and(|parent| parent.tag_name().name() == "file")
    })?;
    normalize_sha256(hash.text()?)
}

/// Address of the newest Protomaps world map.
pub async fn latest_map_build(client: &reqwest::Client) -> Result<String, CatalogError> {
    let url = reqwest::Url::parse(PROTOMAPS_BUILDS_URL).map_err(|e| CatalogError::NotFound(e.to_string()))?;
    let builds = get_text(client, url).await?;
    newest_build(&builds)
        .map(|key| format!("{PROTOMAPS_BUILD_BASE}/{key}"))
        .ok_or_else(|| CatalogError::NotFound("no world map build is listed".into()))
}

fn newest_build(json: &str) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Build {
        key: String,
    }
    serde_json::from_str::<Vec<Build>>(json)
        .ok()?
        .into_iter()
        .map(|build| build.key)
        .filter(|key| {
            key.strip_suffix(".pmtiles")
                .is_some_and(|date| date.len() == 8 && date.bytes().all(|b| b.is_ascii_digit()))
        })
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(file: &str, length: &str) -> String {
        format!(
            r#"<entry><name>wikipedia_sv_all</name><link type="text/html" href="https://browse.library.kiwix.org/x"/>
            <link rel="http://opds-spec.org/acquisition/open-access" type="application/x-zim" href="{file}" length="{length}"/></entry>"#
        )
    }

    fn feed(entries: &[String]) -> String {
        format!(r#"<?xml version="1.0"?><feed xmlns="http://www.w3.org/2005/Atom">{}</feed>"#, entries.concat())
    }

    #[test]
    fn picks_the_newest_edition_of_the_right_flavour() {
        let base = "https://lb.download.kiwix.org/zim/wikipedia/";
        let feed = feed(&[
            link(&format!("{base}wikipedia_sv_all_maxi_2025-10.zim.meta4"), "1"),
            link(&format!("{base}wikipedia_sv_all_maxi_2026-11.zim.meta4"), "17000"),
            link(&format!("{base}wikipedia_sv_all_nopic_2026-12.zim.meta4"), "3"),
            link(&format!("{base}wikipedia_sv_all_maxi_extra_2026-12.zim.meta4"), "4"),
        ]);
        let found = newest_zim(&feed, "wikipedia_sv_all_maxi").unwrap();
        assert_eq!(found.url, format!("{base}wikipedia_sv_all_maxi_2026-11.zim"));
        assert_eq!(found.filename, "wikipedia_sv_all_maxi_2026-11.zim");
        assert_eq!(found.size, 17000);
        assert!(newest_zim(&feed, "wikipedia_sv_all_mini").is_none());
    }

    #[test]
    fn ignores_foreign_hosts_and_broken_feeds() {
        for href in [
            "https://evil.example/wikipedia_sv_all_maxi_2026-11.zim",
            "https://notkiwix.org/wikipedia_sv_all_maxi_2026-11.zim",
            "http://download.kiwix.org/wikipedia_sv_all_maxi_2026-11.zim",
            "file:///etc/wikipedia_sv_all_maxi_2026-11.zim",
        ] {
            assert!(newest_zim(&feed(&[link(href, "1")]), "wikipedia_sv_all_maxi").is_none(), "{href}");
        }
        assert!(newest_zim("<html><p>Please confirm", "x").is_none());
    }

    #[test]
    fn reads_the_whole_file_hash_from_a_metalink() {
        let (piece, whole) = ("a".repeat(64), "B".repeat(64));
        let xml = format!(
            r#"<metalink xmlns="urn:ietf:params:xml:ns:metalink"><file name="a.zim"><size>5</size>
            <pieces length="4" type="sha-256"><hash type="sha-256">{piece}</hash></pieces>
            <hash type="md5">00</hash><hash type="sha-256">{whole}</hash></file></metalink>"#
        );
        assert_eq!(metalink_sha256(&xml), Some(whole.to_lowercase()));
        assert_eq!(metalink_sha256("<metalink/>"), None);
    }

    #[test]
    fn picks_the_newest_dated_build() {
        let json = r#"[{"key":"20261220.pmtiles","size":1},{"key":"20261222.pmtiles"},{"key":"v9.pmtiles"},{"key":"../99999999.pmtiles"}]"#;
        assert_eq!(newest_build(json).as_deref(), Some("20261222.pmtiles"));
        assert_eq!(newest_build("{}"), None);
    }

    #[test]
    fn slugs() {
        assert!(is_valid_slug("nhs.uk_en_medicines"));
        for bad in ["", "a/b", "a b", "a&b=c", "å"] {
            assert!(!is_valid_slug(bad), "{bad}");
        }
    }
}

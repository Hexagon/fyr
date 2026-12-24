//! Fyr Core — Shared types, data models, and configuration
//!
//! This crate contains:
//! - Data structures for content (maps, books, POIs)
//! - Download task management types
//! - Configuration management

pub mod types;
pub mod config;
pub mod fsutil;
pub mod settings;
pub mod proxy;
pub mod tls;

pub use types::*;
pub use config::Config;
pub use fsutil::write_atomic;
pub use settings::{AppSettings, GeoPosition};
pub use proxy::TrustedProxies;
pub use tls::{TlsConfig, TlsMode};

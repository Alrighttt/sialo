use crate::cli::{GlobalArgs, Transport};
use crate::error::LoggerError;
use chrono::{DateTime, TimeDelta, Utc};
use sia_storage::{AppKey, AppMetadata, Builder, BuilderError, Sdk};
use sia_core::types::Hash256;
use std::fs::OpenOptions;
use std::str::FromStr;
use thiserror::Error;
use url::Url;

/// The default app metadata for sialo connections.
pub(crate) fn default_app_metadata() -> AppMetadata {
    AppMetadata {
        id: Hash256::from_str(
            "c0000000000000000000000000000000000000000000000000000000000000de",
        )
        .expect("A valid Hash256"),
        name: "sialo",
        description: "A CLI for uploading, downloading, and managing files on Sia",
        service_url: "https://example.com",
        logo_url: None,
        callback_url: None,
    }
}

/// Parse a duration string like "1h", "10d", "4w" or an exact ISO 8601
/// timestamp like "2026-03-30T18:00:00Z" into an absolute DateTime<Utc>.
pub(crate) fn parse_expiry(s: &str) -> Result<DateTime<Utc>, String> {
    let s = s.trim();
    if let Some(num_str) = s.strip_suffix('w') {
        let n: i64 = num_str
            .parse()
            .map_err(|_| format!("invalid number in '{s}'"))?;
        return Utc::now()
            .checked_add_signed(TimeDelta::weeks(n))
            .ok_or_else(|| "duration overflow".to_string());
    }
    if let Some(num_str) = s.strip_suffix('d') {
        let n: i64 = num_str
            .parse()
            .map_err(|_| format!("invalid number in '{s}'"))?;
        return Utc::now()
            .checked_add_signed(TimeDelta::days(n))
            .ok_or_else(|| "duration overflow".to_string());
    }
    if let Some(num_str) = s.strip_suffix('h') {
        let n: i64 = num_str
            .parse()
            .map_err(|_| format!("invalid number in '{s}'"))?;
        return Utc::now()
            .checked_add_signed(TimeDelta::hours(n))
            .ok_or_else(|| "duration overflow".to_string());
    }

    s.parse::<DateTime<Utc>>()
        .map_err(|e| format!("expected duration (1h, 10d, 4w) or ISO 8601 timestamp: {e}"))
}

#[derive(Debug, Error)]
pub(crate) enum ParseAppKeyError {
    #[error("Failed to parse app key from hex: {0}")]
    FromHex(#[from] hex::FromHexError),
    #[error("Failed to parse app key from hex, expected 32 bytes, got {0} bytes")]
    HexLength(usize),
}

pub(crate) fn parse_app_key(s: &str) -> Result<AppKey, ParseAppKeyError> {
    let s = s.trim();
    let bytes = hex::decode(s)?;
    if bytes.len() != 32 {
        return Err(ParseAppKeyError::HexLength(bytes.len()));
    }
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&bytes);
    Ok(AppKey::import(arr))
}

#[derive(Debug, Error)]
pub(crate) enum BuildSdkError {
    #[error("Failed to create Builder: {0}")]
    NewBuilder(BuilderError),
    #[error("Failed to parse app key: {0}")]
    ParseAppKey(#[from] ParseAppKeyError),
    #[error("Failed to connect: {0}")]
    Connected(BuilderError),
    #[error("Failed to connect, connected return None")]
    ConnectionFailed,
}

pub(crate) async fn build_sdk(
    app_key: &AppKey,
    indexer_url: &Url,
    _transport: Transport,
) -> Result<Sdk, BuildSdkError> {
    let builder = Builder::new(indexer_url.clone(), default_app_metadata())
        .map_err(BuildSdkError::NewBuilder)?;

    let sdk = builder
        .connected(app_key)
        .await
        .map_err(BuildSdkError::Connected)?
        .ok_or_else(|| BuildSdkError::ConnectionFailed)?;
    Ok(sdk)
}

pub(crate) fn init_logger(cli: &GlobalArgs) -> Result<(), LoggerError> {
    let mut builder = pretty_env_logger::formatted_builder();

    // Set log level from clap args or RUST_LOG if set
    builder.filter_level(cli.log_level);
    builder.parse_env("RUST_LOG");

    // If a log file is specified, redirect output to it
    if let Some(path) = &cli.log_path {
        // Ensure parent directories exist
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| LoggerError::CreateParentDir {
                source: e,
                path: path.clone(),
            })?;
        }

        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|e| LoggerError::CreateLogFile {
                source: e,
                path: path.clone(),
            })?;

        builder.target(pretty_env_logger::env_logger::Target::Pipe(Box::new(file)));
    };

    builder.init();
    Ok(())
}

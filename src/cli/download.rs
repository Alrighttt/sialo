use crate::cli::Transport;
use crate::util::{BuildSdkError, build_sdk, parse_app_key};
use clap::Parser;
use sia_storage::{DownloadError as IndexdDownloadError, DownloadOptions, Error as IndexdError};
use sia_core::types::Hash256;
use std::io::Write;
use std::path::PathBuf;
use thiserror::Error;
use tokio::fs::OpenOptions;
use url::Url;

#[derive(Debug, Error)]
pub(crate) enum DownloadError {
    #[error("Failed to create sdk: {0}")]
    NewSdk(#[from] BuildSdkError),
    #[error("Failed to fetch object: {0}")]
    FetchObject(IndexdError),
    #[error("Failed to fetch shared object: {0}")]
    SharedObject(IndexdError),
    #[error("Failed to parse object hash: {0}")]
    ParseHash(String),
    #[error("failed to create parent directories for file {path}: {source}")]
    CreateParentDir {
        #[source]
        source: std::io::Error,
        path: PathBuf,
    },
    #[error("failed to create file {path}: {source}")]
    CreateFile {
        #[source]
        source: std::io::Error,
        path: PathBuf,
    },
    #[error("Failed to download file: {0}")]
    DownloadFile(IndexdDownloadError),
    #[error("Failed to write downloaded bytes: {0}")]
    WriteFile(std::io::Error),
}

#[derive(Parser, Debug)]
#[command(name = "download")]
pub(crate) struct DownloadArgs {
    /// The URL of the indexer API
    #[arg(
        short = 'u',
        default_value = "https://app.sia.storage",
        global = true,
        env = "INDEXER_URL"
    )]
    pub indexer_url: Url,

    /// The application key seed in hex format (32 bytes / 64 hex chars)
    #[arg(long, short, env = "APP_KEY", hide_env_values = true)]
    pub app_key: String,

    /// A share URL (sia://) or object hash
    #[arg(value_name = "SOURCE")]
    pub source: String,

    /// The path where the file will be saved
    #[arg(long, short = 'o')]
    pub output_file: PathBuf,
}

pub(crate) async fn download(
    args: &DownloadArgs,
    transport: Transport,
) -> Result<(), DownloadError> {
    let app_key = parse_app_key(&args.app_key).map_err(BuildSdkError::from)?;
    let sdk = build_sdk(&app_key, &args.indexer_url, transport).await?;

    let src = args.source.trim();
    let object = if src.starts_with("sia://") {
        sdk.shared_object(src)
            .await
            .map_err(DownloadError::SharedObject)?
    } else {
        let hash: Hash256 = src
            .parse()
            .map_err(|_| DownloadError::ParseHash(src.to_string()))?;
        sdk.object(&hash)
            .await
            .map_err(DownloadError::FetchObject)?
    };

    if let Some(parent) = args.output_file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| DownloadError::CreateParentDir {
            source: e,
            path: args.output_file.clone(),
        })?;
    }

    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(args.output_file.clone())
        .await
        .map_err(|e| DownloadError::CreateFile {
            source: e,
            path: args.output_file.clone(),
        })?;

    let total_slabs = object.slabs().len() as u64;
    eprint!("\rDownloaded slabs: 0/{total_slabs}");
    let _ = std::io::stderr().flush();

    let mut download = sdk
        .download(&object, DownloadOptions::default())
        .map_err(DownloadError::DownloadFile)?;
    tokio::io::copy(&mut download, &mut file)
        .await
        .map_err(DownloadError::WriteFile)?;

    eprintln!("\rDownloaded slabs: {total_slabs}/{total_slabs}");
    eprintln!("Saved to {}", args.output_file.display());
    Ok(())
}

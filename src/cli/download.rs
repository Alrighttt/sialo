use crate::cli::Transport;
use crate::util::{BuildSdkError, build_sdk, parse_private_key};
use clap::Parser;
use indexd::DownloadOptions;
use indexd::{DownloadError as IndexdDownloadError, Error as IndexdError};
use sia::signing::PrivateKey;
use sia::types::Hash256;
use std::io::Write;
use std::path::PathBuf;
use thiserror::Error;
use tokio::fs::OpenOptions;
use tokio::sync::mpsc;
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

    /// The application private key in hex format
    /// ( obtained via ./sialo register )
    #[arg(long, short, env = "APP_KEY", hide_env_values = true, value_parser = parse_private_key)]
    pub app_key: PrivateKey,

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
    let sdk = build_sdk(&args.app_key, &args.indexer_url, transport).await?;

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

    // Ensure parent directories exist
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

    let mut download_options = DownloadOptions::default();
    let (tx, mut rx) = mpsc::unbounded_channel::<u64>();
    download_options.slab_downloaded = Some(tx);

    let total_slabs = object.slabs().len() as u64;
    eprint!("\rDownloaded slabs: 0/{total_slabs}");
    let _ = std::io::stderr().flush();
    let progress_task = tokio::spawn(async move {
        let mut done = 0u64;
        while rx.recv().await.is_some() {
            done += 1;
            eprint!("\rDownloaded slabs: {done}/{total_slabs}");
            let _ = std::io::stderr().flush();
        }
        eprintln!();
    });

    sdk.download(&mut file, &object, download_options)
        .await
        .map_err(DownloadError::DownloadFile)?;

    if let Err(e) = progress_task.await {
        eprintln!("Progress task error: {e}");
    }

    Ok(())
}

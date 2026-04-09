use crate::cli::Transport;
use crate::util::{BuildSdkError, build_sdk, parse_expiry, parse_app_key};
use chrono::{DateTime, Utc};
use clap::Parser;
use sia_storage::{Error as IndexdError, Object, UploadError as IndexdUploadError, UploadOptions};
use sia_core::rhp4::SECTOR_SIZE;
use std::path::PathBuf;
use thiserror::Error;
use tokio::fs::File;
use url::Url;

#[derive(Debug, Error)]
pub(crate) enum UploadError {
    #[error("Failed to create sdk: {0}")]
    NewSdk(#[from] BuildSdkError),
    #[error("Failed to open file: {0} {1}")]
    OpenFile(PathBuf, std::io::Error),
    #[error("Failed to upload file: {0}")]
    Upload(#[from] IndexdUploadError),
    #[error("Failed to pin object: {0}")]
    Pin(#[from] IndexdError),
}

#[derive(Parser, Debug)]
#[command(name = "upload")]
pub(crate) struct UploadArgs {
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

    /// The file to upload
    #[arg(value_name = "FILE")]
    pub file: PathBuf,

    /// If provided, generate a share URL that expires at this time
    /// (e.g. 1h, 10d, 4w, or 2026-03-30T18:00:00Z)
    #[arg(short = 't', value_parser = parse_expiry)]
    pub share_until: Option<DateTime<Utc>>,
}

pub(crate) async fn upload(args: &UploadArgs, transport: Transport) -> Result<(), UploadError> {
    let app_key = parse_app_key(&args.app_key).map_err(BuildSdkError::from)?;
    let sdk = build_sdk(&app_key, &args.indexer_url, transport).await?;

    let input = File::open(&args.file)
        .await
        .map_err(|e| UploadError::OpenFile(args.file.clone(), e))?;

    let upload_options = UploadOptions::default();

    let file_size = input
        .metadata()
        .await
        .map_err(|e| UploadError::OpenFile(args.file.clone(), e))?
        .len();
    let shards_per_slab = (upload_options.data_shards + upload_options.parity_shards) as u64;
    let slab_data_size = upload_options.data_shards as u64 * SECTOR_SIZE as u64;
    let slab_count = file_size.div_ceil(slab_data_size);
    let total_shards = slab_count * shards_per_slab;
    eprintln!("Uploading {} ({total_shards} shards across {slab_count} slabs)", args.file.display());

    let object = sdk.upload(Object::default(), input, upload_options).await?;

    sdk.pin_object(&object).await?;

    if let Some(valid_until) = args.share_until {
        let url = sdk
            .share_object(&object, valid_until)
            .map_err(UploadError::Pin)?;
        println!("{}", &url);
    } else {
        println!("Object id: {}", object.id());
    }
    Ok(())
}

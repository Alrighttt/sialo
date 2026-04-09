use crate::cli::Transport;
use crate::util::{BuildSdkError, build_sdk, parse_expiry, parse_app_key};
use chrono::{DateTime, Utc};
use clap::Parser;
use sia_storage::Error as IndexdError;

use sia_core::types::Hash256;
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub(crate) enum ShareError {
    #[error("Failed to create sdk: {0}")]
    NewSdk(#[from] BuildSdkError),
    #[error("Failed to fetch object: {0}")]
    FetchObject(IndexdError),
    #[error("Failed to share object: {0}")]
    ShareObject(IndexdError),
}

#[derive(Parser, Debug)]
#[command(
    name = "share",
    after_long_help = "\
Examples:
  Share for 4 weeks:
    sialo share -s <OBJECT_HASH> -t 4w

  Share for 10 days:
    sialo share -s <OBJECT_HASH> -t 10d

  Share for 1 hour:
    sialo share -s <OBJECT_HASH> -t 1h

  Share until a specific date:
    sialo share -s <OBJECT_HASH> -t 2026-12-31T23:59:59Z"
)]
pub(crate) struct ShareArgs {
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
    #[arg(long, short, env = "APP_KEY", hide_env_values = true)]
    pub app_key: String,

    /// The object hash of the file to share
    /// ( obtained via ./sialo upload )
    #[arg(long, short = 's')]
    pub object_hash: Hash256,

    /// The expiration time for the share link
    /// (e.g. 1h, 10d, 4w, or 2026-03-30T18:00:00Z)
    #[arg(long, short = 't', value_parser = parse_expiry)]
    pub share_until: DateTime<Utc>,

}

pub(crate) async fn share(args: &ShareArgs, transport: Transport) -> Result<(), ShareError> {
    let app_key = parse_app_key(&args.app_key).map_err(BuildSdkError::from)?;
    let sdk = build_sdk(&app_key, &args.indexer_url, transport).await?;

    let object = sdk
        .object(&args.object_hash)
        .await
        .map_err(ShareError::FetchObject)?;
    let url = sdk
        .share_object(&object, args.share_until)
        .map_err(ShareError::ShareObject)?;
    println!("{}", &url);
    Ok(())
}

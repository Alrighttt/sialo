use crate::cli::Transport;
use crate::util::{BuildSdkError, build_sdk, parse_app_key};
use clap::Parser;
use sia_storage::Error as IndexdError;

use sia_core::types::Hash256;
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub(crate) enum DeleteError {
    #[error("Failed to create sdk: {0}")]
    NewSdk(#[from] BuildSdkError),
    #[error("Failed to delete object: {0}")]
    FetchObject(#[from] IndexdError),
}

#[derive(Parser, Debug)]
#[command(name = "delete")]
pub(crate) struct DeleteArgs {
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

    /// The object hash of the file to delete
    /// ( obtained via ./sialo upload )
    #[arg(value_name = "OBJECT_HASH")]
    pub object_hash: Hash256,

}

pub(crate) async fn delete(args: &DeleteArgs, transport: Transport) -> Result<(), DeleteError> {
    let app_key = parse_app_key(&args.app_key).map_err(BuildSdkError::from)?;
    let sdk = build_sdk(&app_key, &args.indexer_url, transport).await?;
    Ok(sdk.delete_object(&args.object_hash).await?)
}

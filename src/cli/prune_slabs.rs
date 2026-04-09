use crate::cli::Transport;
use crate::util::{BuildSdkError, build_sdk, parse_app_key};
use clap::Parser;
use sia_storage::Error as IndexdError;

use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub(crate) enum PruneSlabsError {
    #[error("Failed to create sdk: {0}")]
    NewSdk(#[from] BuildSdkError),
    #[error("Failed to prune slabs: {0}")]
    FetchObject(#[from] IndexdError),
}

#[derive(Parser, Debug)]
#[command(name = "prune_slabs")]
pub(crate) struct PruneSlabsArgs {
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

}

pub(crate) async fn prune_slabs(
    args: &PruneSlabsArgs,
    transport: Transport,
) -> Result<(), PruneSlabsError> {
    let app_key = parse_app_key(&args.app_key).map_err(BuildSdkError::from)?;
    let sdk = build_sdk(&app_key, &args.indexer_url, transport).await?;
    Ok(sdk.prune_slabs().await?)
}

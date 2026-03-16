use crate::util::APP_METADATA;
use clap::Parser;
use indexd::{Builder, BuilderError};
use thiserror::Error;
use url::Url;

#[derive(Debug, Error)]
pub(crate) enum RegisterError {
    #[error("Failed to create Builder: {0}")]
    NewBuilder(BuilderError),
    #[error("request_connection failed: {0}")]
    RequestConnection(BuilderError),
    #[error("wait_for_approval failed: {0}")]
    WaitForApproval(BuilderError),
    #[error("Failed to register: {0}")]
    Register(BuilderError),
}

#[derive(Parser, Debug)]
#[command(name = "register", about)]
pub(crate) struct RegisterArgs {
    /// The URL of the indexer API
    #[arg(
        long = "indexer-url",
        short = 'u',
        default_value = "https://app.sia.storage",
        global = true,
        env = "INDEXER_URL"
    )]
    pub indexer_url: Url,

    /// The mnemonic used to derive the application key
    ///
    /// Can be provided via:
    ///   --seed-phrase
    ///   or the SEED_PHRASE environment variable
    ///
    /// (Use `sialo generate-seed` to generate a new one)
    #[arg(long = "seed-phrase", short = 's', env = "SEED_PHRASE")]
    pub seed_phrase: String,
}

pub(crate) async fn register(args: &RegisterArgs) -> Result<(), RegisterError> {
    let builder =
        Builder::new(args.indexer_url.clone(), APP_METADATA).map_err(RegisterError::NewBuilder)?;

    let builder = builder
        .request_connection()
        .await
        .map_err(RegisterError::RequestConnection)?;

    println!(
        "Please approve the app connection by visiting the following URL: {}",
        builder.response_url()
    );

    let builder = builder
        .wait_for_approval()
        .await
        .map_err(RegisterError::WaitForApproval)?;

    let sdk = builder
        .register(&args.seed_phrase)
        .await
        .map_err(RegisterError::Register)?;

    println!("Application key: {}", hex::encode(sdk.app_key()));
    Ok(())
}

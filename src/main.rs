use clap::Parser;

pub(crate) mod error;
use error::Error;

pub(crate) mod cli;
use cli::{Command, GlobalArgs};

mod util;
use util::init_logger;

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("{e}"); // Use Display, not Debug
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Error> {
    rustls::crypto::CryptoProvider::install_default(rustls::crypto::ring::default_provider())
        .expect("install ring CryptoProvider");

    let cli = GlobalArgs::parse();

    init_logger(&cli)?;

    let transport = cli.transport;
    match &cli.command {
        Command::Register(args) => cli::register(args, transport).await?,
        Command::Upload(args) => cli::upload(args, transport).await?,
        Command::UploadSite(args) => cli::upload_site(args, transport).await?,
        Command::Download(args) => cli::download(args, transport).await?,
        Command::Delete(args) => cli::delete(args, transport).await?,
        Command::PruneSlabs(args) => cli::prune_slabs(args, transport).await?,
        Command::Share(args) => cli::share(args, transport).await?,
        Command::Objects(args) => cli::objects(args, transport).await?,
    }

    Ok(())
}

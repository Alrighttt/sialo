use crate::cli::Transport;
use crate::util::{BuildSdkError, build_sdk, parse_app_key, parse_expiry};
use chrono::{DateTime, TimeDelta, Utc};
use clap::Parser;
use serde_json::json;
use sia_storage::{Error as IndexdError, Object, UploadError as IndexdUploadError, UploadOptions};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use thiserror::Error;
use tokio::fs::File;
use url::Url;

/// Default share-URL validity when the caller doesn't provide `-t`.
/// 100 years is effectively "forever" from a user perspective and
/// stays comfortably inside the Unix timestamp range.
fn default_validity() -> DateTime<Utc> {
    Utc::now() + TimeDelta::days(365 * 100)
}

#[derive(Debug, Error)]
pub(crate) enum UploadSiteError {
    #[error("Failed to create sdk: {0}")]
    NewSdk(#[from] BuildSdkError),
    #[error("Failed to read directory {path}: {source}")]
    WalkDir {
        #[source]
        source: std::io::Error,
        path: PathBuf,
    },
    #[error("Directory contains no files: {0}")]
    EmptyDir(PathBuf),
    #[error("Failed to open file {path}: {source}")]
    OpenFile {
        #[source]
        source: std::io::Error,
        path: PathBuf,
    },
    #[error("Failed during packed upload: {0}")]
    PackedUpload(#[from] IndexdUploadError),
    #[error("Failed to pin object: {0}")]
    Pin(IndexdError),
    #[error("Failed to generate share URL: {0}")]
    Share(IndexdError),
    #[error("Failed to serialize manifest: {0}")]
    Serialize(#[from] serde_json::Error),
    #[error("packed upload returned {got} objects, expected {want}")]
    ObjectCountMismatch { got: usize, want: usize },
}

#[derive(Parser, Debug)]
#[command(name = "upload-site")]
pub(crate) struct UploadSiteArgs {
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

    /// The directory to upload as a sia-site
    #[arg(value_name = "DIR")]
    pub directory: PathBuf,

    /// How long the share URLs in the manifest (and the outer site
    /// share URL) remain valid. Accepts durations like `1h`, `10d`,
    /// `4w`, or ISO 8601 timestamps. Defaults to 100 years.
    #[arg(short = 't', value_parser = parse_expiry)]
    pub share_until: Option<DateTime<Utc>>,
}

/// Dotfiles and macOS metadata we always skip when walking the
/// directory tree — mirrors the Sialo Browser's Upload Site panel.
fn is_skipped_segment(name: &str) -> bool {
    name.starts_with('.') || name == "__MACOSX"
}

/// Recursive walk. Returns `(relative_path, absolute_path)` pairs
/// sorted by relative path so the upload order is deterministic.
fn walk_files(root: &Path) -> Result<Vec<(String, PathBuf)>, UploadSiteError> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = std::fs::read_dir(&dir).map_err(|source| UploadSiteError::WalkDir {
            source,
            path: dir.clone(),
        })?;
        for entry in entries {
            let entry = entry.map_err(|source| UploadSiteError::WalkDir {
                source,
                path: dir.clone(),
            })?;
            let name = entry.file_name().to_string_lossy().to_string();
            if is_skipped_segment(&name) {
                continue;
            }
            let path = entry.path();
            let ftype = entry.file_type().map_err(|source| UploadSiteError::WalkDir {
                source,
                path: path.clone(),
            })?;
            if ftype.is_dir() {
                stack.push(path);
            } else if ftype.is_file() {
                let rel = path
                    .strip_prefix(root)
                    .expect("entry is under root by construction")
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push((rel, path));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

pub(crate) async fn upload_site(
    args: &UploadSiteArgs,
    transport: Transport,
) -> Result<(), UploadSiteError> {
    let app_key = parse_app_key(&args.app_key).map_err(BuildSdkError::from)?;
    let sdk = build_sdk(&app_key, &args.indexer_url, transport).await?;

    let files = walk_files(&args.directory)?;
    if files.is_empty() {
        return Err(UploadSiteError::EmptyDir(args.directory.clone()));
    }

    eprintln!(
        "Packing {} file{} from {}",
        files.len(),
        if files.len() == 1 { "" } else { "s" },
        args.directory.display(),
    );

    // Pack files into shared slabs — much cheaper than one full slab
    // per small file.
    let mut packed = sdk.upload_packed(UploadOptions::default())?;
    for (rel, path) in &files {
        let f = File::open(path)
            .await
            .map_err(|source| UploadSiteError::OpenFile {
                source,
                path: path.clone(),
            })?;
        packed.add(f).await?;
        eprintln!("  + {rel}");
    }

    eprintln!("Finalizing upload ({} slab(s))...", packed.slabs());
    let objects = packed.finalize().await?;
    if objects.len() != files.len() {
        return Err(UploadSiteError::ObjectCountMismatch {
            got: objects.len(),
            want: files.len(),
        });
    }

    let validity = args.share_until.unwrap_or_else(default_validity);

    // Pin each file + generate a share URL for the manifest entry.
    // Using share URLs (not bare IDs) means the manifest resolves
    // from any account, not just the one that uploaded it.
    let mut manifest_files: BTreeMap<String, String> = BTreeMap::new();
    for ((rel, _), object) in files.iter().zip(objects.iter()) {
        sdk.pin_object(object).await.map_err(UploadSiteError::Pin)?;
        let url = sdk
            .share_object(object, validity)
            .map_err(UploadSiteError::Share)?;
        manifest_files.insert(rel.clone(), url.to_string());
        eprintln!("  pinned {rel} -> {}", object.id());
    }

    // Build + upload the manifest itself. Can't go through the packed
    // handle above because its bytes depend on the share URLs we just
    // generated.
    let manifest = json!({
        "type": "sia-site",
        "version": 1,
        "files": manifest_files,
    });
    let bytes = serde_json::to_vec_pretty(&manifest)?;
    eprintln!("Uploading manifest ({} bytes)", bytes.len());
    // `sdk.upload` requires a reader with a `'static` lifetime, so
    // wrap the owned `Vec<u8>` in a Cursor rather than borrowing a
    // slice off the stack.
    let reader = std::io::Cursor::new(bytes);
    let manifest_object = sdk
        .upload(Object::default(), reader, UploadOptions::default())
        .await?;
    sdk.pin_object(&manifest_object)
        .await
        .map_err(UploadSiteError::Pin)?;

    // Output. When the user passed `-t` we emit a full share URL;
    // otherwise just the bare `sia-site://<manifestId>` form.
    if args.share_until.is_some() {
        let share = sdk
            .share_object(&manifest_object, validity)
            .map_err(UploadSiteError::Share)?;
        let sia_share = share.to_string();
        let rest = sia_share.strip_prefix("sia://").unwrap_or(&sia_share);
        println!("sia-site://{rest}");
    } else {
        println!("sia-site://{}", manifest_object.id());
    }

    Ok(())
}

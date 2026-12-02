//! Toolkit images a node holds: one whole copy per digest under the artifact root's
//! `toolkits/`, each fetched from the durable origin through the remote process and kept only
//! once the SHA-256 of what was read is its digest. One fetch runs per digest at a time; a
//! fetch that fails removes its partial file. No peer serves an image.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use agentrun_vmm_driver::Driver;
use ahash::AHashMap;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};

use crate::engine::Engine;
use crate::error::{EngineError, Result};
use crate::subsystems::{RemoteFile, RemoteStore};

/// A pushed toolkit image: its digest (`sha256:<hex>`) and size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolkitImageRef {
    /// The image's digest.
    pub digest: String,
    /// Its size in bytes.
    pub size_bytes: u64,
}

/// The one fetch of each image path in flight.
fn flights() -> &'static Mutex<AHashMap<PathBuf, Arc<Mutex<()>>>> {
    static FLIGHTS: OnceLock<Mutex<AHashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    FLIGHTS.get_or_init(|| Mutex::new(AHashMap::new()))
}

fn invalid(what: impl Into<String>) -> EngineError {
    EngineError::invalid(what)
}

fn io<'a>(what: &'static str, path: &'a Path) -> impl FnOnce(std::io::Error) -> EngineError + 'a {
    move |error| EngineError::Io {
        what,
        path: path.to_path_buf(),
        error,
        location: snafu::location!(),
    }
}

/// The hex of a `sha256:<hex>` digest.
fn digest_hex(digest: &str) -> Result<&str> {
    match digest.strip_prefix("sha256:") {
        Some(hex)
            if hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) =>
        {
            Ok(hex)
        }
        _ => Err(invalid(format!("a toolkit image digest `{digest}`"))),
    }
}

/// The SHA-256 of a file, `sha256:<hex>`.
fn file_digest(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path).map_err(io("open a toolkit image", path))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let read = file
            .read(&mut buf)
            .map_err(io("read a toolkit image", path))?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    Ok(format!("sha256:{:x}", hasher.finalize()))
}

/// Where `dir` keeps the image `digest`.
pub fn toolkit_path(dir: &Path, digest: &str) -> Result<PathBuf> {
    Ok(dir.join(digest_hex(digest)?))
}

/// Holds the image in `dir`: an image already held (whole, of its size) is answered; another
/// is fetched through `remote` before `deadline_unix_ms`, checked against its digest and kept.
pub fn hold_image(
    remote: &dyn RemoteStore,
    dir: &Path,
    image: &ToolkitImageRef,
    deadline_unix_ms: u64,
) -> Result<PathBuf> {
    let path = toolkit_path(dir, &image.digest)?;
    let flight = Arc::clone(flights().lock().entry(path.clone()).or_default());
    let _one = flight.lock();
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() == image.size_bytes) {
        return Ok(path);
    }
    std::fs::create_dir_all(dir).map_err(io("create the toolkits directory", dir))?;
    let staging = dir.join(format!(".fetch-{}", digest_hex(&image.digest)?));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(io("create a toolkit fetch", &staging))?;
    let outcome = (|| {
        remote
            .fetch(
                &[RemoteFile {
                    digest: image.digest.clone(),
                    size: image.size_bytes,
                    name: "image".to_owned(),
                }],
                &staging,
                deadline_unix_ms,
                None,
            )
            .map_err(|error| EngineError::RemoteRefused {
                what: format!("a fetch of toolkit image {}", image.digest),
                reason: error.to_string(),
                retryable: true,
                location: snafu::location!(),
            })?;
        let fetched = staging.join("image");
        let read = file_digest(&fetched)?;
        if read != image.digest {
            return Err(invalid(format!(
                "a toolkit image read as {read}, not {}",
                image.digest
            )));
        }
        std::fs::rename(&fetched, &path).map_err(io("keep a toolkit image", &path))?;
        Ok(path.clone())
    })();
    let _ = std::fs::remove_dir_all(&staging);
    outcome
}

/// The images `dir` holds whole, by digest.
pub fn held_images(dir: &Path) -> Vec<ToolkitImageRef> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut held: Vec<ToolkitImageRef> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let digest = format!("sha256:{name}");
            digest_hex(&digest).ok()?;
            let size_bytes = entry.metadata().ok()?.len();
            Some(ToolkitImageRef { digest, size_bytes })
        })
        .collect();
    held.sort_by(|a, b| a.digest.cmp(&b.digest));
    held
}

impl<D: Driver + 'static> Engine<D> {
    /// The directory the node keeps toolkit images in.
    pub fn toolkits_dir(&self) -> PathBuf {
        self.core.settings.toolkits_dir()
    }

    /// Holds a toolkit image before `deadline_unix_ms`: fetched from the durable origin where
    /// the node does not hold it, and checked against its digest.
    pub fn hold_toolkit(&self, image: &ToolkitImageRef, deadline_unix_ms: u64) -> Result<PathBuf> {
        self.core.check_alive()?;
        hold_image(
            self.core.remote.as_ref(),
            &self.toolkits_dir(),
            image,
            deadline_unix_ms,
        )
    }

    /// The toolkit images the node holds.
    pub fn held_toolkits(&self) -> Vec<ToolkitImageRef> {
        held_images(&self.toolkits_dir())
    }
}

#[cfg(test)]
#[path = "toolkits.test.rs"]
mod tests;

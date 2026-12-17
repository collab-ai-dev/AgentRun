//! The files a cell pushes to a node and what the node lets go of them: tools images and guest
//! kernels in the tools pool (`<data dir>/tools/<hex>.img`), toolkit images under the artifact
//! root's `toolkits/` (`<hex>`).
//!
//! A pushed pool file is held through the fetch a start's pull makes: a file held whole is not
//! fetched again, and a fetched one is hashed against its digest before the pool takes it. A
//! pushed toolkit image is held as a start holds it.
//!
//! An eviction removes each file of a store whose name is a digest, that nothing keeps and that
//! is older than its bound. The caller names what its push and its template targets keep; every
//! sandbox row of the node that has not ended keeps the tools image and the toolkit images it
//! names, so a restore of it here finds them; the tools pool also keeps the node's configured
//! drive, by digest and by inode. A guest that has a removed file open keeps reading it. A name
//! that is not a digest (a staging directory, a drive placed under another name) is never
//! removed.

use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use agentrun_identity::ObjectDigest;
use agentrun_vmm_driver::Driver;
use ahash::AHashSet;

use crate::engine::Engine;
use crate::entry::registered::PoolPin;
use crate::error::Result;
use crate::subsystems::RemoteStore;

/// How long a fetched file is kept though nothing keeps it.
pub const KEEP_UNNAMED: Duration = Duration::from_secs(3_600);

/// The suffix of a file of the tools pool.
const POOL_SUFFIX: &str = ".img";

/// What one eviction removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Evicted {
    /// The files removed.
    pub files: usize,
    /// Their bytes.
    pub bytes: u64,
}

impl Evicted {
    /// Both evictions' sums.
    pub fn and(self, other: Evicted) -> Evicted {
        Evicted {
            files: self.files + other.files,
            bytes: self.bytes.saturating_add(other.bytes),
        }
    }
}

/// The hex digest a store's file is named by, `<64 lower-case hex><suffix>`; none for any other
/// name.
pub(crate) fn named_digest<'a>(name: &'a str, suffix: &str) -> Option<&'a str> {
    let hex = name.strip_suffix(suffix)?;
    (hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))).then_some(hex)
}

/// The hex of a `sha256:<hex>` digest; any other text as it is.
pub(crate) fn hex_of(digest: &str) -> &str {
    digest.strip_prefix("sha256:").unwrap_or(digest)
}

/// Removes from `dir` every regular file named by a digest (`<hex><suffix>`) that `keep` does
/// not hold, whose device and inode `spared` does not name, and whose last change is at least
/// `older_than` before `now`. A file whose time is ahead of `now` is kept.
pub(crate) fn evict_unkept(
    dir: &Path,
    suffix: &str,
    keep: &AHashSet<String>,
    spared: &[(u64, u64)],
    older_than: Duration,
    now: SystemTime,
) -> Evicted {
    let mut evicted = Evicted::default();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return evicted;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(hex) = name.to_str().and_then(|name| named_digest(name, suffix)) else {
            continue;
        };
        if keep.contains(hex) {
            continue;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || spared.contains(&(meta.dev(), meta.ino())) {
            continue;
        }
        let old = meta
            .modified()
            .ok()
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|age| age >= older_than);
        if !old {
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {
                evicted.files += 1;
                evicted.bytes = evicted.bytes.saturating_add(meta.len());
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "an unkept file was not removed");
            }
        }
    }
    evicted
}

/// Holds `pin` in the tools pool under `data_dir`, fetched through `remote` before
/// `deadline_unix_ms` where the pool does not hold it whole; answers its path.
pub(crate) fn hold_pool_file(
    remote: &dyn RemoteStore,
    data_dir: &Path,
    origin: &str,
    pin: &PoolPin,
    deadline_unix_ms: u64,
) -> Result<PathBuf> {
    crate::entry::pull::hold_pool(
        remote,
        data_dir,
        origin,
        std::slice::from_ref(pin),
        deadline_unix_ms,
    )?;
    Ok(pin.path(data_dir))
}

impl<D: Driver + 'static> Engine<D> {
    /// Holds a pushed tools image or kernel in the tools pool before `deadline_unix_ms`: fetched
    /// at its copy where the pool does not hold it whole, and hashed before the pool takes it.
    pub fn hold_pool_file(&self, pin: &PoolPin, deadline_unix_ms: u64) -> Result<PathBuf> {
        let core = &self.core;
        core.check_alive()?;
        let origin = core
            .settings
            .durable_origin
            .as_deref()
            .unwrap_or("the node's origin");
        hold_pool_file(
            core.remote.as_ref(),
            &core.settings.data_dir,
            origin,
            pin,
            deadline_unix_ms,
        )
    }

    /// The tools images and the toolkit images, by hex digest, that the node's sandbox rows that
    /// have not ended name.
    fn named_by_rows(&self) -> (AHashSet<String>, AHashSet<String>) {
        let mut tools = AHashSet::new();
        let mut toolkits = AHashSet::new();
        for entry in self.core.store.live_rows() {
            if let Some(image) = &entry.record.tools_image {
                tools.insert(hex_of(image).to_owned());
            }
            let mounts = crate::entry::toolkits::toolkits_of(&entry);
            let exports = crate::entry::toolkits::exports_of(&entry);
            let named = mounts
                .iter()
                .map(|mount| mount.digest.as_str())
                .chain(exports.exports.iter().map(|export| export.digest.as_str()));
            toolkits.extend(named.map(|digest| hex_of(digest).to_owned()));
        }
        (tools, toolkits)
    }

    /// Removes from the tools pool every file older than `older_than` that `keep` does not
    /// name, no sandbox row of the node names and that is not the node's configured drive.
    pub fn evict_tools_pool(&self, keep: &[ObjectDigest], older_than: Duration) -> Evicted {
        let core = &self.core;
        let (mut kept, _) = self.named_by_rows();
        kept.extend(
            keep.iter()
                .map(|digest| hex_of(&digest.to_string()).to_owned()),
        );
        let mut configured = Vec::new();
        if let Some(kit) = &core.settings.guest {
            kept.insert(hex_of(&kit.tools.image.digest.to_string()).to_owned());
            configured.push(kit.tools.image.path.as_path());
            configured.extend(kit.kernel.as_ref().map(|kernel| kernel.as_path()));
        }
        if let Some(base) = &core.settings.guest_base {
            configured.extend(base.kernel.as_ref().map(|kernel| kernel.as_path()));
        }
        let spared: Vec<(u64, u64)> = configured
            .into_iter()
            .filter_map(|path| std::fs::metadata(path).ok())
            .map(|meta| (meta.dev(), meta.ino()))
            .collect();
        evict_unkept(
            &core.settings.data_dir.join("tools"),
            POOL_SUFFIX,
            &kept,
            &spared,
            older_than,
            SystemTime::now(),
        )
    }

    /// Removes from the toolkits directory every image older than `older_than` that `keep`
    /// (`sha256:<hex>` digests) does not name and no sandbox row of the node names.
    pub fn evict_toolkits(&self, keep: &[String], older_than: Duration) -> Evicted {
        let (_, mut kept) = self.named_by_rows();
        kept.extend(keep.iter().map(|digest| hex_of(digest).to_owned()));
        evict_unkept(
            &self.toolkits_dir(),
            "",
            &kept,
            &[],
            older_than,
            SystemTime::now(),
        )
    }
}

#[cfg(test)]
#[path = "pushed_tools.test.rs"]
mod tests;

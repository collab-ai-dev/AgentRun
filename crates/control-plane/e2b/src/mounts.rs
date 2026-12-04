//! A create's `volumeMounts` as live mounts: each is a provider's volume the guest mounts over NFS, named
//! `vol<i>`, kept out of every checkpoint and mounted again at each resume.

use agentrun_api::models::{
    LiveFs, LiveFsCapture, LiveFsDelivery, MountAccess, MountDeclaration, MountSnapshotPolicy,
    MountSource, MountSourceKind,
};
use agentrun_domain::{GuestPath, ProviderName, Volume, check_guest_paths};
use snafu::ResultExt;

use crate::error::{InvalidFieldSnafu, Result, invalid};
use crate::wire::models::SandboxVolumeMount;

/// The most volume mounts of a create.
pub const MAX_VOLUME_MOUNTS: usize = 16;

/// The most bytes of a subpath.
const SUBPATH_MAX_BYTES: usize = 512;

const FIELD: &str = "volumeMounts";

/// One volume mount's `name`: `<provider>://<volume>[/<subpath>][?secret=<ref>&access=<access>&cache=<bool>]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VolumeUrl {
    /// The provider.
    pub provider: ProviderName,
    /// The provider's volume.
    pub volume: Volume,
    /// The directory of the volume the mount shows, if not its root.
    pub subpath: Option<String>,
    /// The credential's reference.
    pub secret: Option<String>,
    /// The access the guest gets; absent is the native default.
    pub access: Option<MountAccess>,
    /// Whether the guest caches the mount's attributes and lookups; absent is the native default.
    pub cache: Option<bool>,
}

impl VolumeUrl {
    /// Parses a volume mount's name.
    pub fn parse(text: &str) -> Result<Self> {
        let Some((provider, rest)) = text.split_once("://") else {
            return invalid(format!(
                "{FIELD}: {text:?} is not <provider>://<volume>[/<subpath>][?<options>]"
            ));
        };
        let provider = ProviderName::parse(provider).context(InvalidFieldSnafu { field: FIELD })?;
        let (location, query) = match rest.split_once('?') {
            Some((location, query)) => (location, Some(query)),
            None => (rest, None),
        };
        let (volume, subpath) = match location.split_once('/') {
            Some((volume, subpath)) => (volume, Some(subpath)),
            None => (location, None),
        };
        let volume = Volume::parse(volume).context(InvalidFieldSnafu { field: FIELD })?;
        let subpath = match subpath {
            None => None,
            Some(subpath) => {
                if subpath.is_empty() || subpath.len() > SUBPATH_MAX_BYTES {
                    return invalid(format!("{FIELD}: a subpath is 1 to 512 bytes"));
                }
                if subpath
                    .split('/')
                    .any(|part| part.is_empty() || part == "." || part == "..")
                {
                    return invalid(format!(
                        "{FIELD}: a subpath has an empty, `.` or `..` component"
                    ));
                }
                Some(subpath.to_owned())
            }
        };
        let mut url = VolumeUrl {
            provider,
            volume,
            subpath,
            secret: None,
            access: None,
            cache: None,
        };
        if let Some(query) = query {
            url.options(query)?;
        }
        Ok(url)
    }

    fn options(&mut self, query: &str) -> Result<()> {
        let mut seen_secret = false;
        let mut seen_access = false;
        let mut seen_cache = false;
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            if value.is_empty() {
                return invalid(format!("{FIELD}: the option {key:?} has no value"));
            }
            let seen = match key {
                "secret" => &mut seen_secret,
                "access" => &mut seen_access,
                "cache" => &mut seen_cache,
                _ => {
                    return invalid(format!(
                        "{FIELD}: unknown option {key:?}; the options are secret, access and cache"
                    ));
                }
            };
            if std::mem::replace(seen, true) {
                return invalid(format!("{FIELD}: the option {key} repeats"));
            }
            match key {
                "secret" => {
                    if !is_secret_ref(value) {
                        return invalid(format!(
                            "{FIELD}: a secret is 1 to 64 of [A-Za-z0-9._-], the first a letter or digit"
                        ));
                    }
                    self.secret = Some(value.to_owned());
                }
                "access" => {
                    self.access = Some(match value {
                        "read_only" => MountAccess::ReadOnly,
                        "exclusive" => MountAccess::Exclusive,
                        "shared_write" => MountAccess::SharedWrite,
                        _ => {
                            return invalid(format!(
                                "{FIELD}: access is read_only, exclusive or shared_write"
                            ));
                        }
                    });
                }
                _ => {
                    self.cache = Some(match value {
                        "true" => true,
                        "false" => false,
                        _ => return invalid(format!("{FIELD}: cache is true or false")),
                    });
                }
            }
        }
        if self.cache == Some(true) && self.access == Some(MountAccess::SharedWrite) {
            return invalid(format!("{FIELD}: a shared_write mount cannot be cached"));
        }
        Ok(())
    }
}

fn is_secret_ref(text: &str) -> bool {
    let b = text.as_bytes();
    !b.is_empty()
        && b.len() <= 64
        && b[0].is_ascii_alphanumeric()
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

/// The live mounts of a create's volume mounts, with the live filesystem that carries them; `None` where the
/// create names none.
pub fn live_mounts(
    mounts: &[SandboxVolumeMount],
) -> Result<Option<(Vec<MountDeclaration>, LiveFs)>> {
    if mounts.is_empty() {
        return Ok(None);
    }
    if mounts.len() > MAX_VOLUME_MOUNTS {
        return invalid(format!("{FIELD}: at most 16"));
    }
    let mut paths = Vec::with_capacity(mounts.len());
    let mut declarations = Vec::with_capacity(mounts.len());
    for (i, mount) in mounts.iter().enumerate() {
        let url = VolumeUrl::parse(&mount.name)?;
        let path = GuestPath::parse(&mount.path).context(InvalidFieldSnafu { field: FIELD })?;
        let mut source = MountSource::new(MountSourceKind::Provider);
        source.provider = Some(url.provider.as_str().to_owned());
        source.volume = Some(url.volume.as_str().to_owned());
        source.subpath = url.subpath;
        source.secret_ref = url.secret;
        source.access = url.access;
        let mut declaration = MountDeclaration::new(
            format!("vol{i}"),
            path.as_str().to_owned(),
            source,
            MountSnapshotPolicy::Excluded,
        );
        declaration.cache = url.cache;
        declarations.push(declaration);
        paths.push(path);
    }
    check_guest_paths(&paths).context(InvalidFieldSnafu { field: FIELD })?;
    let live_fs = LiveFs::new(LiveFsDelivery::Nfs, LiveFsCapture::RemountOnResume);
    Ok(Some((declarations, live_fs)))
}

#[cfg(test)]
#[path = "mounts.test.rs"]
mod tests;

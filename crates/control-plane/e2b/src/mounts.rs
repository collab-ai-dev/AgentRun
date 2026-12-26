//! A create's `volumeMounts` as live mounts: each is a provider's volume the guest mounts over NFS, kept out
//! of every checkpoint and mounted again at each resume. A mount at the fixed path of one of the version's
//! mount slots binds that slot: it takes the slot's name, and the slot's access where its own name states
//! none. A version with no slots takes any path: the mount is named `vol<i>`, and one that states no access
//! is `shared_write`, as several sandboxes may write one E2B volume. A mount may bound its cache
//! (`cache_secs`, `cache_lookups`) and name the sandbox's hold budget before each pause (`hold_budget_ms`),
//! one value for the sandbox; the ranges, and whether a mount is cached, are the native create's rules.

use agentrun_api::models::{
    LiveFs, LiveFsCapture, LiveFsDelivery, MountAccess, MountCacheLookups, MountDeclaration,
    MountSnapshotPolicy, MountSource, MountSourceKind,
};
use agentrun_domain::{
    GuestPath, MountSlots, ProviderName, SlotRequest, Volume, check_guest_paths,
};
use snafu::ResultExt;

use crate::error::{InvalidFieldSnafu, Result, invalid};
use crate::wire::models::SandboxVolumeMount;

/// The most volume mounts of a create.
pub const MAX_VOLUME_MOUNTS: usize = 16;

/// The most bytes of a subpath.
const SUBPATH_MAX_BYTES: usize = 512;

const FIELD: &str = "volumeMounts";

/// One volume mount's `name`: `<provider>://<volume>[/<subpath>][?<options>]`, the options `secret`, `access`,
/// `cache`, `cache_secs`, `cache_lookups` and `hold_budget_ms`, each at most once.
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
    /// The access the name states; none leaves it to the slot the mount binds, else `shared_write`.
    pub access: Option<MountAccess>,
    /// Whether the guest caches the mount's attributes and lookups; absent is the native default.
    pub cache: Option<bool>,
    /// The longest a cached mount keeps an attribute, in seconds; absent is the native default.
    pub cache_secs: Option<u32>,
    /// Which lookups a cached mount keeps; absent is the native default.
    pub cache_lookups: Option<MountCacheLookups>,
    /// How long the sandbox's hold before each pause may take, in milliseconds.
    pub hold_budget_ms: Option<u32>,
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
            // A slash at the end is a way to write a directory; the volume's own root has no subpath.
            Some((volume, subpath)) => {
                let subpath = subpath.trim_end_matches('/');
                (volume, (!subpath.is_empty()).then_some(subpath))
            }
            None => (location, None),
        };
        let volume = Volume::parse(volume).context(InvalidFieldSnafu { field: FIELD })?;
        let subpath = match subpath {
            None => None,
            Some(subpath) => {
                if subpath.len() > SUBPATH_MAX_BYTES {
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
            cache_secs: None,
            cache_lookups: None,
            hold_budget_ms: None,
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
        let mut seen_cache_secs = false;
        let mut seen_cache_lookups = false;
        let mut seen_hold_budget = false;
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            if value.is_empty() {
                return invalid(format!("{FIELD}: the option {key:?} has no value"));
            }
            let seen = match key {
                "secret" => &mut seen_secret,
                "access" => &mut seen_access,
                "cache" => &mut seen_cache,
                "cache_secs" => &mut seen_cache_secs,
                "cache_lookups" => &mut seen_cache_lookups,
                "hold_budget_ms" => &mut seen_hold_budget,
                _ => {
                    return invalid(format!(
                        "{FIELD}: unknown option {key:?}; the options are secret, access, cache, cache_secs, \
                         cache_lookups and hold_budget_ms"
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
                "cache" => {
                    self.cache = Some(match value {
                        "true" => true,
                        "false" => false,
                        _ => return invalid(format!("{FIELD}: cache is true or false")),
                    });
                }
                "cache_secs" => {
                    let Ok(secs) = value.parse::<u32>() else {
                        return invalid(format!("{FIELD}: cache_secs is a number of seconds"));
                    };
                    self.cache_secs = Some(secs);
                }
                "cache_lookups" => {
                    self.cache_lookups = Some(match value {
                        "all" => MountCacheLookups::All,
                        "positive" => MountCacheLookups::Positive,
                        _ => return invalid(format!("{FIELD}: cache_lookups is all or positive")),
                    });
                }
                _ => {
                    let Ok(budget) = value.parse::<u32>() else {
                        return invalid(format!(
                            "{FIELD}: hold_budget_ms is a number of milliseconds"
                        ));
                    };
                    self.hold_budget_ms = Some(budget);
                }
            }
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

/// A create's volume mounts, each parsed, with the hold budget a mount names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Volumes {
    mounts: Vec<(VolumeUrl, GuestPath)>,
    hold_budget_ms: Option<u32>,
}

impl Volumes {
    /// Parses a create's volume mounts. Two mounts that name two hold budgets are refused: the budget is
    /// the sandbox's, one value.
    pub fn parse(mounts: &[SandboxVolumeMount]) -> Result<Self> {
        if mounts.len() > MAX_VOLUME_MOUNTS {
            return invalid(format!("{FIELD}: at most 16"));
        }
        let mut volumes = Volumes::default();
        for (i, mount) in mounts.iter().enumerate() {
            let url = VolumeUrl::parse(&mount.name)?;
            if let Some(budget) = url.hold_budget_ms {
                match volumes.hold_budget_ms {
                    Some(named) if named != budget => {
                        return invalid(format!(
                            "{FIELD}[{i}] names hold_budget_ms {budget}, and an earlier mount names {named}: \
                             the budget is the sandbox's, one value"
                        ));
                    }
                    _ => volumes.hold_budget_ms = Some(budget),
                }
            }
            let path = GuestPath::parse(&mount.path).context(InvalidFieldSnafu { field: FIELD })?;
            volumes.mounts.push((url, path));
        }
        check_guest_paths(volumes.mounts.iter().map(|(_, path)| path))
            .context(InvalidFieldSnafu { field: FIELD })?;
        Ok(volumes)
    }

    /// The live mounts, with the live filesystem that carries them; `None` where the create names none and
    /// the version needs none. `slots` are the version's: a version with slots takes mounts at their paths
    /// alone, and one that needs a volume the create does not bring is refused.
    pub fn declared(self, slots: &MountSlots) -> Result<Option<(Vec<MountDeclaration>, LiveFs)>> {
        let mut declarations = Vec::with_capacity(self.mounts.len());
        let mut bound = Vec::new();
        for (i, (url, path)) in self.mounts.into_iter().enumerate() {
            let slot = slots
                .as_slice()
                .iter()
                .find(|slot| slot.guest_path() == Some(&path));
            let name = match slot {
                Some(slot) => {
                    bound.push(SlotRequest {
                        name: slot.name().clone(),
                        provider: Some(url.provider.clone()),
                        guest_path: Some(path.clone()),
                        volume: Some(url.volume.clone()),
                        access: url.access.map(native_access),
                    });
                    slot.name().as_str().to_owned()
                }
                None if slots.as_slice().is_empty() => format!("vol{i}"),
                None => {
                    return invalid(format!(
                        "{FIELD}: {} is no mount slot of the template",
                        path.as_str()
                    ));
                }
            };
            let access = url.access.unwrap_or_else(|| {
                slot.map_or(MountAccess::SharedWrite, |slot| {
                    public_access(slot.access())
                })
            });
            if url.cache == Some(true) && access == MountAccess::SharedWrite {
                return invalid(match url.access {
                    Some(_) => format!("{FIELD}: a shared_write mount cannot be cached"),
                    None => format!(
                        "{FIELD}[{i}]: a mount with cache=true names access=exclusive or access=read_only"
                    ),
                });
            }
            let mut source = MountSource::new(MountSourceKind::Provider);
            source.provider = Some(url.provider.as_str().to_owned());
            source.volume = Some(url.volume.as_str().to_owned());
            source.subpath = url.subpath;
            source.secret_ref = url.secret;
            source.access = Some(access);
            let mut declaration =
                MountDeclaration::new(name, source, MountSnapshotPolicy::Excluded);
            declaration.guest_path = Some(path.as_str().to_owned());
            declaration.cache = url.cache;
            declaration.cache_secs = url.cache_secs;
            declaration.cache_lookups = url.cache_lookups;
            declarations.push(declaration);
        }
        if let Some(open) = slots
            .as_slice()
            .iter()
            .find(|slot| slot.required() && !bound.iter().any(|b| b.name == *slot.name()))
        {
            return invalid(match open.guest_path() {
                Some(path) => format!("{FIELD}: the template needs a volume at {}", path.as_str()),
                None => format!(
                    "{FIELD}: the template needs a volume in its slot {}, which fixes no path: an E2B create \
                     cannot name it",
                    open.name().as_str()
                ),
            });
        }
        slots
            .bind(&bound)
            .context(InvalidFieldSnafu { field: FIELD })?;
        if declarations.is_empty() {
            return Ok(None);
        }
        let mut live_fs = LiveFs::new(LiveFsDelivery::Nfs, LiveFsCapture::RemountOnResume);
        live_fs.hold_budget_ms = self.hold_budget_ms;
        Ok(Some((declarations, live_fs)))
    }
}

fn native_access(access: MountAccess) -> agentrun_domain::MountAccess {
    match access {
        MountAccess::ReadOnly => agentrun_domain::MountAccess::ReadOnly,
        MountAccess::Exclusive => agentrun_domain::MountAccess::Exclusive,
        MountAccess::SharedWrite => agentrun_domain::MountAccess::SharedWrite,
    }
}

fn public_access(access: agentrun_domain::MountAccess) -> MountAccess {
    match access {
        agentrun_domain::MountAccess::ReadOnly => MountAccess::ReadOnly,
        agentrun_domain::MountAccess::Exclusive => MountAccess::Exclusive,
        agentrun_domain::MountAccess::SharedWrite => MountAccess::SharedWrite,
    }
}

#[cfg(test)]
#[path = "mounts.test.rs"]
mod tests;

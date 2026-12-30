//! Mount declarations: a name (also the virtio-fs tag), an absolute guest path, a source with its
//! delivery, and a snapshot policy; and the set of one start's mounts.
//!
//! [`Declaration::new`] checks every rule of a declaration together and its serde goes through
//! it, so a declaration frozen into a ledger row is as valid as one the node admitted. The mount
//! domain is never a field: the node mints it from the authenticated tenant
//! ([`MountDomain`](crate::MountDomain)).

use std::collections::BTreeMap;
use std::fmt;

use agentrun_domain::{GuestPath, MountAccess, ProviderName, SlotName, Volume, check_guest_paths};
use agentrun_identity::DiskVersionId;
use agentrun_vmm_ir::{HostPath, MAX_FS_QUEUE_SIZE};
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::error::{DomainSnafu, MountError, Result, invalid};

/// A mount's name: 1 to 32 characters of `[a-z0-9._-]`, the first and last a letter or digit.
/// It is also the virtio-fs tag of a device mount, and a live mount's name is the slot's it
/// binds, so the name has the slot name's one spelling.
pub type MountName = SlotName;

/// The longest socket path a Unix socket address holds.
pub const MAX_SOCKET_PATH_BYTES: usize = 107;
/// The longest export identity of an external socket.
pub const MAX_EXPORT_ID_BYTES: usize = 512;
/// The most request queues of a filesystem device.
pub const MAX_REQUEST_QUEUES: u16 = 64;
/// The step of a DAX window, in MiB.
pub const DAX_STEP_MIB: u64 = 2;
/// The largest DAX window, in MiB.
pub const MAX_DAX_MIB: u64 = 1 << 20;
/// The most options of an in-band mount.
pub const MAX_IN_BAND_OPTIONS: usize = 64;
/// The largest mode of a scratch disk's fresh root.
pub const MAX_SCRATCH_MODE: u16 = 0o7777;
/// The longest a cached live mount keeps an attribute where its declaration names no bound.
pub const DEFAULT_CACHE_SECS: u32 = 60;
/// The longest bound of a cached live mount's attributes a declaration may name.
pub const MAX_CACHE_SECS: u32 = 3_600;

/// Which lookups a cached live mount keeps.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum CacheLookups {
    /// Every lookup, a failed one too: a name another writer adds is seen once the failed
    /// lookup's directory is asked again.
    #[default]
    All,
    /// Only the lookups of a name that exists: a name another writer adds is seen at once.
    Positive,
}

impl CacheLookups {
    /// The value's text, as NFS's `lookupcache` takes it.
    pub const fn as_str(self) -> &'static str {
        match self {
            CacheLookups::All => "all",
            CacheLookups::Positive => "positive",
        }
    }
}

/// What the guest's cache of a live mount keeps: an attribute for up to `secs`, of a file and of
/// a directory alike, and the `lookups` it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LiveCache {
    pub secs: u32,
    pub lookups: CacheLookups,
}

impl LiveCache {
    /// The cache of a mount that names no bound: attributes for 3 to 60 s of a file and 30 to
    /// 60 s of a directory, the bounds NFS gives as its defaults, and every lookup.
    pub const DEFAULT: LiveCache = LiveCache {
        secs: DEFAULT_CACHE_SECS,
        lookups: CacheLookups::All,
    };

    /// The cache's NFS options. An attribute's first time is the defaults' lower bound (3 s of a
    /// file, 30 s of a directory) or the bound, the less, and the kernel doubles it up to the
    /// bound while the attribute does not change; a file opens with no close-to-open check.
    pub fn options(self) -> String {
        let max = self.secs;
        format!(
            "acregmin={},acregmax={max},acdirmin={},acdirmax={max},lookupcache={},nocto",
            max.min(3),
            max.min(30),
            self.lookups.as_str()
        )
    }
}

/// The kind of a mount's source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    /// A live host directory, served over vhost-user-fs by the node's exporter.
    HostDirectory,
    /// A vhost-user-fs socket someone else's daemon serves.
    ExternalSocket,
    /// A scratch disk of a stated size.
    Ephemeral,
    /// A provider's volume the guest mounts over NFS from a server of the node.
    Provider,
    /// The guest runs its own client; the node mediates nothing.
    InBand,
}

impl SourceKind {
    /// The kind's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            SourceKind::HostDirectory => "host_directory",
            SourceKind::ExternalSocket => "external_socket",
            SourceKind::Ephemeral => "ephemeral",
            SourceKind::Provider => "provider",
            SourceKind::InBand => "in_band",
        }
    }

    /// How the source reaches the guest.
    pub const fn delivery(self) -> Delivery {
        match self {
            SourceKind::HostDirectory | SourceKind::ExternalSocket | SourceKind::Ephemeral => {
                Delivery::Device
            }
            SourceKind::Provider => Delivery::Nfs,
            SourceKind::InBand => Delivery::InBand,
        }
    }

    /// The family of the source's data: fixed by its semantics, with no fallback.
    pub const fn family(self) -> Family {
        match self {
            SourceKind::Ephemeral => Family::Block,
            SourceKind::HostDirectory | SourceKind::ExternalSocket => Family::VirtioFs,
            SourceKind::Provider => Family::Nfs,
            SourceKind::InBand => Family::InBand,
        }
    }

    /// Whether the source can carry `policy`: only a live filesystem may be captured read-only.
    pub const fn allows(self, policy: SnapshotPolicy) -> bool {
        match policy {
            SnapshotPolicy::Excluded => true,
            SnapshotPolicy::ReadOnly => {
                matches!(self, SourceKind::HostDirectory | SourceKind::ExternalSocket)
            }
        }
    }
}

impl fmt::Display for SourceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How a mount reaches the guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Delivery {
    /// A device the VM gets: a filesystem device or a scratch disk.
    Device,
    /// An NFS export of a server of the node.
    Nfs,
    /// The guest's own client.
    InBand,
}

/// The data family of a source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    /// A block device.
    Block,
    /// A virtio-fs device over vhost-user.
    VirtioFs,
    /// NFSv3 over the node's forwards.
    Nfs,
    /// Not mediated.
    InBand,
}

/// What a checkpoint does with a mount's data. No policy rolls external data back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotPolicy {
    /// No snapshot carries the data.
    Excluded,
    /// The mount is read-only, so a snapshot may stand on it.
    ReadOnly,
}

/// The cache preset of a filesystem device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CachePreset {
    /// Data that never changes: everything cached.
    ImmutableLongTtl,
    /// One writer: the guest writes back. Exclusive access only.
    ExclusiveWriteback,
    /// Other writers: the cache revalidates. The only preset of a `shared_write` mount.
    SharedConservative,
}

impl CachePreset {
    /// The preset's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            CachePreset::ImmutableLongTtl => "immutable_long_ttl",
            CachePreset::ExclusiveWriteback => "exclusive_writeback",
            CachePreset::SharedConservative => "shared_conservative",
        }
    }

    /// The exporter's cache flags for the preset.
    pub const fn virtiofsd_args(self) -> &'static [&'static str] {
        match self {
            CachePreset::ImmutableLongTtl => &["--cache=always"],
            CachePreset::ExclusiveWriteback => &["--cache=auto", "--writeback"],
            CachePreset::SharedConservative => &["--cache=auto"],
        }
    }
}

/// The DAX window of a filesystem device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawDax", into = "RawDax")]
pub enum Dax {
    /// No window.
    Disabled,
    /// A read-only window of this many MiB, a positive multiple of 2.
    Window { size_mib: u64 },
}

impl Dax {
    /// A window: read-only, of a positive multiple of 2 MiB up to 1 TiB.
    pub fn window(size_mib: u64, read_only: bool) -> Result<Self> {
        if !read_only {
            return invalid("a DAX window", "a window is read-only");
        }
        if size_mib == 0 || !size_mib.is_multiple_of(DAX_STEP_MIB) || size_mib > MAX_DAX_MIB {
            return invalid("a DAX window", "a positive multiple of 2 MiB up to 1 TiB");
        }
        Ok(Dax::Window { size_mib })
    }

    /// Whether the device has a window.
    pub const fn is_window(self) -> bool {
        matches!(self, Dax::Window { .. })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDax {
    mode: DaxMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size_mib: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    read_only: Option<bool>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum DaxMode {
    Disabled,
    Window,
}

impl TryFrom<RawDax> for Dax {
    type Error = MountError;

    fn try_from(raw: RawDax) -> Result<Self> {
        match (raw.mode, raw.size_mib) {
            (DaxMode::Disabled, None) if raw.read_only.is_none() => Ok(Dax::Disabled),
            (DaxMode::Disabled, _) => invalid("a DAX setting", "a disabled window has no fields"),
            (DaxMode::Window, Some(size_mib)) => Dax::window(size_mib, raw.read_only == Some(true)),
            (DaxMode::Window, None) => invalid("a DAX window", "a window names its size"),
        }
    }
}

impl From<Dax> for RawDax {
    fn from(dax: Dax) -> Self {
        match dax {
            Dax::Disabled => RawDax {
                mode: DaxMode::Disabled,
                size_mib: None,
                read_only: None,
            },
            Dax::Window { size_mib } => RawDax {
                mode: DaxMode::Window,
                size_mib: Some(size_mib),
                read_only: Some(true),
            },
        }
    }
}

/// A filesystem device's profile: its DAX window, cache preset and queue shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawProfile", into = "RawProfile")]
pub struct DeviceProfile {
    dax: Dax,
    cache: CachePreset,
    request_queues: u16,
    queue_size: u16,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProfile {
    dax: Dax,
    cache: CachePreset,
    request_queues: u64,
    queue_size: u64,
}

impl DeviceProfile {
    /// The profile of a device mount that names none: no window, the conservative cache, one
    /// request queue of 1,024 entries.
    pub const DEFAULT: DeviceProfile = DeviceProfile {
        dax: Dax::Disabled,
        cache: CachePreset::SharedConservative,
        request_queues: 1,
        queue_size: MAX_FS_QUEUE_SIZE,
    };

    /// A profile: 1 to 64 request queues, a queue size that is a power of two up to 1,024.
    pub fn new(dax: Dax, cache: CachePreset, request_queues: u64, queue_size: u64) -> Result<Self> {
        let request_queues = match u16::try_from(request_queues) {
            Ok(n) if (1..=MAX_REQUEST_QUEUES).contains(&n) => n,
            _ => return invalid("a device profile", "1 to 64 request queues"),
        };
        let queue_size = match u16::try_from(queue_size) {
            Ok(n) if n.is_power_of_two() && n <= MAX_FS_QUEUE_SIZE => n,
            _ => {
                return invalid(
                    "a device profile",
                    "a queue size that is a power of two up to 1,024",
                );
            }
        };
        Ok(DeviceProfile {
            dax,
            cache,
            request_queues,
            queue_size,
        })
    }

    /// The DAX window.
    pub const fn dax(&self) -> Dax {
        self.dax
    }

    /// The cache preset.
    pub const fn cache(&self) -> CachePreset {
        self.cache
    }

    /// The request queues.
    pub const fn request_queues(&self) -> u16 {
        self.request_queues
    }

    /// The size of each queue.
    pub const fn queue_size(&self) -> u16 {
        self.queue_size
    }
}

impl TryFrom<RawProfile> for DeviceProfile {
    type Error = MountError;

    fn try_from(raw: RawProfile) -> Result<Self> {
        DeviceProfile::new(raw.dax, raw.cache, raw.request_queues, raw.queue_size)
    }
}

impl From<DeviceProfile> for RawProfile {
    fn from(profile: DeviceProfile) -> Self {
        RawProfile {
            dax: profile.dax,
            cache: profile.cache,
            request_queues: u64::from(profile.request_queues),
            queue_size: u64::from(profile.queue_size),
        }
    }
}

/// The filesystem of a scratch disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScratchFs {
    Ext4,
    Xfs,
}

impl ScratchFs {
    /// The filesystem's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            ScratchFs::Ext4 => "ext4",
            ScratchFs::Xfs => "xfs",
        }
    }
}

impl fmt::Display for ScratchFs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

macro_rules! checked_text {
    ($(#[$meta:meta])* $name:ident, $check:path) => {
        $(#[$meta])*
        #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(Box<str>);

        impl $name {
            /// Parses the text.
            pub fn parse(text: &str) -> Result<Self> {
                $check(text)?;
                Ok($name(text.into()))
            }

            /// The text.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0)
            }
        }

        impl TryFrom<String> for $name {
            type Error = MountError;

            fn try_from(text: String) -> Result<Self> {
                $name::parse(&text)
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.0.into()
            }
        }
    };
}

checked_text!(
    /// The owner of a scratch disk's fresh root: a user name the guest's `/etc/passwd` resolves,
    /// or a decimal uid. 1 to 32 characters of `[A-Za-z0-9_.-]`, the first not `-`.
    ScratchOwner,
    check_owner
);

checked_text!(
    /// A path below a provider's volume: 1 to 512 bytes, relative, with no empty, `.` or `..`
    /// component, no control character and no backslash.
    Subpath,
    check_subpath
);

checked_text!(
    /// The name of a credential file under the tenant's credentials directory: 1 to 64
    /// characters of `[A-Za-z0-9._-]`, the first a letter or digit. It never names a path.
    SecretRef,
    check_secret_ref
);

checked_text!(
    /// The export identity of an external daemon's socket: 1 to 512 visible ASCII characters.
    /// The compatibility fingerprint of a filesystem device pins it.
    ExportId,
    check_export_id
);

impl ScratchOwner {
    /// The uid, where the owner is a decimal number.
    pub fn uid(&self) -> Option<u32> {
        if self.0.bytes().all(|b| b.is_ascii_digit()) {
            self.0.parse().ok()
        } else {
            None
        }
    }
}

fn check_owner(text: &str) -> Result<()> {
    let b = text.as_bytes();
    if b.is_empty() || b.len() > 32 {
        return invalid("a scratch disk's owner", "1 to 32 characters");
    }
    let allowed = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-');
    if !b.iter().all(|&c| allowed(c)) || b[0] == b'-' {
        return invalid(
            "a scratch disk's owner",
            "characters of [A-Za-z0-9_.-], the first not `-`",
        );
    }
    Ok(())
}

fn check_subpath(text: &str) -> Result<()> {
    agentrun_domain::check_subpath(text).context(DomainSnafu {
        what: "a provider's volume",
    })
}

fn check_secret_ref(text: &str) -> Result<()> {
    let b = text.as_bytes();
    if b.is_empty() || b.len() > 64 {
        return invalid("a secret reference", "1 to 64 characters");
    }
    let allowed = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-');
    if !b[0].is_ascii_alphanumeric() || !b.iter().all(|&c| allowed(c)) {
        return invalid(
            "a secret reference",
            "characters of [A-Za-z0-9._-], the first a letter or digit",
        );
    }
    Ok(())
}

fn check_export_id(text: &str) -> Result<()> {
    if text.is_empty() || text.len() > MAX_EXPORT_ID_BYTES {
        return invalid("an export identity", "1 to 512 characters");
    }
    if !text.bytes().all(|b| b.is_ascii_graphic()) {
        return invalid("an export identity", "visible ASCII characters only");
    }
    Ok(())
}

/// The mode of a scratch disk's fresh root: 0 to 0o7777.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct ScratchMode(u16);

impl ScratchMode {
    /// A mode of at most 0o7777.
    pub fn new(mode: u32) -> Result<Self> {
        match u16::try_from(mode) {
            Ok(mode) if mode <= MAX_SCRATCH_MODE => Ok(ScratchMode(mode)),
            _ => invalid("a scratch disk's mode", "0 to 0o7777"),
        }
    }

    /// The mode bits.
    pub const fn bits(self) -> u16 {
        self.0
    }
}

impl fmt::Debug for ScratchMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ScratchMode({:#o})", self.0)
    }
}

impl TryFrom<u32> for ScratchMode {
    type Error = MountError;

    fn try_from(mode: u32) -> Result<Self> {
        ScratchMode::new(mode)
    }
}

impl From<ScratchMode> for u32 {
    fn from(mode: ScratchMode) -> Self {
        u32::from(mode.0)
    }
}

/// A scratch disk: its size, filesystem, and the owner and mode of its fresh root.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScratchSpec {
    /// The size asked; admission rounds it up to whole GiB.
    pub size_bytes: u64,
    pub fs: ScratchFs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<ScratchOwner>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ScratchMode>,
    /// The disk keeps versions: it holds the tenant's work, and no capture may leave it out.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keeps_versions: bool,
    /// The version that the disk begins as. Such a disk keeps versions itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_version: Option<DiskVersionId>,
}

impl ScratchSpec {
    /// Whether the disk keeps versions: it was asked to, or it begins as one.
    pub fn versioned(&self) -> bool {
        self.keeps_versions || self.from_version.is_some()
    }
}

/// A live host directory, exported by the node's virtiofsd.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostDirectory {
    pub path: HostPath,
    pub access: MountAccess,
}

/// A vhost-user-fs socket someone else's daemon serves.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalSocket {
    /// The socket: absolute, at most 107 bytes.
    pub socket_path: HostPath,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export_id: Option<ExportId>,
    pub access: MountAccess,
}

/// A provider's volume, served to the guest over NFS by a server of the node.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderMount {
    pub provider: ProviderName,
    pub volume: Volume,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subpath: Option<Subpath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret_ref: Option<SecretRef>,
    pub access: MountAccess,
}

/// A mount the guest's own client makes: a provider, a volume and the client's options.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InBandMount {
    pub provider: ProviderName,
    pub volume: Volume,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
}

/// Where a mount's data comes from.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    HostDirectory(HostDirectory),
    ExternalSocket(ExternalSocket),
    Ephemeral(ScratchSpec),
    Provider(ProviderMount),
    InBand(InBandMount),
}

impl Source {
    /// The source's kind.
    pub const fn kind(&self) -> SourceKind {
        match self {
            Source::HostDirectory(_) => SourceKind::HostDirectory,
            Source::ExternalSocket(_) => SourceKind::ExternalSocket,
            Source::Ephemeral(_) => SourceKind::Ephemeral,
            Source::Provider(_) => SourceKind::Provider,
            Source::InBand(_) => SourceKind::InBand,
        }
    }

    /// The access the guest gets: a scratch disk is the guest's alone, and an in-band mount is
    /// not mediated.
    pub const fn access(&self) -> Option<MountAccess> {
        match self {
            Source::HostDirectory(d) => Some(d.access),
            Source::ExternalSocket(s) => Some(s.access),
            Source::Ephemeral(_) => Some(MountAccess::Exclusive),
            Source::Provider(p) => Some(p.access),
            Source::InBand(_) => None,
        }
    }
}

/// The fields of a declaration, unchecked. [`Declaration::new`] checks them together.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclarationFields {
    pub name: MountName,
    pub guest_path: GuestPath,
    pub source: Source,
    pub snapshot_policy: SnapshotPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_profile: Option<DeviceProfile>,
    /// A provider's volume alone: whether the guest caches attributes and lookups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache: Option<bool>,
    /// A cached live mount alone: the longest the guest keeps an attribute, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_secs: Option<u32>,
    /// A cached live mount alone: which lookups the guest keeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_lookups: Option<CacheLookups>,
}

/// A checked mount declaration.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "DeclarationFields", into = "DeclarationFields")]
pub struct Declaration(DeclarationFields);

impl Declaration {
    /// Checks a declaration's fields together.
    pub fn new(fields: DeclarationFields) -> Result<Self> {
        check(&fields)?;
        Ok(Declaration(fields))
    }

    /// The fields.
    pub fn fields(&self) -> &DeclarationFields {
        &self.0
    }

    /// The name, also the virtio-fs tag.
    pub fn name(&self) -> &MountName {
        &self.0.name
    }

    /// The guest path.
    pub fn guest_path(&self) -> &GuestPath {
        &self.0.guest_path
    }

    /// The source.
    pub fn source(&self) -> &Source {
        &self.0.source
    }

    /// The source's kind.
    pub fn kind(&self) -> SourceKind {
        self.0.source.kind()
    }

    /// The snapshot policy.
    pub fn snapshot_policy(&self) -> SnapshotPolicy {
        self.0.snapshot_policy
    }

    /// The access the guest gets, where the node mediates it.
    pub fn access(&self) -> Option<MountAccess> {
        self.0.source.access()
    }

    /// Whether the guest may only read.
    pub fn read_only(&self) -> bool {
        self.access() == Some(MountAccess::ReadOnly)
    }

    /// The device profile of a filesystem mount: the declared one, else the default.
    pub fn device_profile(&self) -> Option<DeviceProfile> {
        match self.kind().family() {
            Family::VirtioFs => Some(self.0.device_profile.unwrap_or(DeviceProfile::DEFAULT)),
            _ => None,
        }
    }

    /// Whether the guest caches a live mount's attributes and names. A `read_only` mount is
    /// cached unless its declaration says otherwise; another only where its declaration asks
    /// (a `shared_write` mount may not). The node's rule, not the agent's.
    pub fn live_cached(&self) -> bool {
        cached(&self.0)
    }

    /// What the guest's cache of a live mount keeps, where the node's rule caches it: the
    /// declaration's bounds, each absent one the default's.
    pub fn live_cache(&self) -> Option<LiveCache> {
        self.live_cached().then(|| LiveCache {
            secs: self.0.cache_secs.unwrap_or(DEFAULT_CACHE_SECS),
            lookups: self.0.cache_lookups.unwrap_or_default(),
        })
    }

    /// The scratch disk, where the mount is one.
    pub fn scratch(&self) -> Option<&ScratchSpec> {
        match &self.0.source {
            Source::Ephemeral(spec) => Some(spec),
            _ => None,
        }
    }

    /// The provider's volume, where the mount is a live mount.
    pub fn live(&self) -> Option<&ProviderMount> {
        match &self.0.source {
            Source::Provider(provider) => Some(provider),
            _ => None,
        }
    }

    /// Whether the mount is a device the VM gets (a filesystem device or a scratch disk).
    pub fn is_device(&self) -> bool {
        self.kind().delivery() == Delivery::Device
    }

    /// Whether the mount is a live filesystem (virtio-fs).
    pub fn is_filesystem(&self) -> bool {
        self.kind().family() == Family::VirtioFs
    }
}

impl TryFrom<DeclarationFields> for Declaration {
    type Error = MountError;

    fn try_from(fields: DeclarationFields) -> Result<Self> {
        Declaration::new(fields)
    }
}

impl From<Declaration> for DeclarationFields {
    fn from(declaration: Declaration) -> Self {
        declaration.0
    }
}

fn check(fields: &DeclarationFields) -> Result<()> {
    if fields.guest_path.is_reserved() {
        return invalid(
            "a mount's guest path",
            "at, under or above a pseudo-filesystem or the agent's state",
        );
    }
    let kind = fields.source.kind();
    match &fields.source {
        Source::ExternalSocket(socket)
            if socket.socket_path.as_str().len() > MAX_SOCKET_PATH_BYTES =>
        {
            return invalid("an external socket", "a socket path of at most 107 bytes");
        }
        Source::Ephemeral(spec) if spec.size_bytes == 0 => {
            return invalid("a scratch disk", "a size of at least one byte");
        }
        Source::Ephemeral(spec) if spec.versioned() => {
            if spec.fs != ScratchFs::Ext4 {
                return invalid("a disk that keeps versions", "the filesystem ext4");
            }
            agentrun_domain::check_versioned_disk_bytes(spec.size_bytes).context(DomainSnafu {
                what: "a disk that keeps versions",
            })?;
            // A disk that begins as a version has its content, with its owner and mode.
            if spec.from_version.is_some() && (spec.owner.is_some() || spec.mode.is_some()) {
                return invalid(
                    "a disk from a version",
                    "no owner and no mode: the version has its own",
                );
            }
        }
        Source::InBand(in_band) => check_in_band_options(&in_band.options)?,
        _ => {}
    }
    if !kind.allows(fields.snapshot_policy) {
        return invalid(
            "a snapshot policy",
            format!("a {kind} source is always excluded"),
        );
    }
    if fields.snapshot_policy == SnapshotPolicy::ReadOnly
        && fields.source.access() != Some(MountAccess::ReadOnly)
    {
        return invalid(
            "a snapshot policy",
            "a read_only policy on a writable mount",
        );
    }
    if let Some(profile) = &fields.device_profile {
        if kind.family() != Family::VirtioFs {
            return invalid(
                "a device profile",
                "only a host directory or an external socket has one",
            );
        }
        check_profile(profile, fields.source.access())?;
    }
    if let Some(cache) = fields.cache {
        let Source::Provider(provider) = &fields.source else {
            return invalid("a mount's cache", "only a provider's volume names one");
        };
        if cache && provider.access == MountAccess::SharedWrite {
            return invalid("a mount's cache", "a guest cache of a shared_write volume");
        }
    }
    if fields.cache_secs.is_some() || fields.cache_lookups.is_some() {
        if !matches!(fields.source, Source::Provider(_)) {
            return invalid(
                "a mount's cache_secs or cache_lookups",
                "only a provider's volume names one",
            );
        }
        if !cached(fields) {
            return invalid(
                "a mount's cache_secs or cache_lookups",
                "a bound of a mount the guest does not cache",
            );
        }
    }
    if let Some(secs) = fields.cache_secs
        && !(1..=MAX_CACHE_SECS).contains(&secs)
    {
        return invalid("a mount's cache_secs", "1 to 3600 seconds");
    }
    Ok(())
}

/// Whether the node's rule caches a live mount: a `read_only` one unless it says otherwise, an
/// `exclusive` one only where it asks, a `shared_write` one never.
fn cached(fields: &DeclarationFields) -> bool {
    match &fields.source {
        Source::Provider(provider) => match provider.access {
            MountAccess::ReadOnly => fields.cache.unwrap_or(true),
            MountAccess::Exclusive => fields.cache.unwrap_or(false),
            MountAccess::SharedWrite => false,
        },
        _ => false,
    }
}

fn check_profile(profile: &DeviceProfile, access: Option<MountAccess>) -> Result<()> {
    if profile.cache == CachePreset::ExclusiveWriteback && access != Some(MountAccess::Exclusive) {
        return invalid(
            "a device profile",
            "a writeback cache without exclusive access",
        );
    }
    if access == Some(MountAccess::SharedWrite) && profile.cache != CachePreset::SharedConservative
    {
        return invalid(
            "a device profile",
            "shared_write access without the conservative cache",
        );
    }
    Ok(())
}

fn check_in_band_options(options: &BTreeMap<String, String>) -> Result<()> {
    if options.len() > MAX_IN_BAND_OPTIONS {
        return invalid("an in-band mount", "at most 64 options");
    }
    let bad = |text: &str| text.bytes().any(|b| b.is_ascii_control() || b == b',');
    for (key, value) in options {
        if key.is_empty() || key.contains('=') || bad(key) || bad(value) {
            return invalid(
                "an in-band option",
                "a non-empty key without `=`, and no comma or control character",
            );
        }
    }
    Ok(())
}

/// The mounts of one start, in name order: names unique, guest paths neither reserved, equal
/// nor nested.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct MountSet(Vec<Declaration>);

impl MountSet {
    /// The mounts, checked together and put in name order.
    pub fn new(mut mounts: Vec<Declaration>) -> Result<Self> {
        mounts.sort_by(|a, b| a.name().cmp(b.name()));
        if mounts
            .windows(2)
            .any(|pair| pair[0].name() == pair[1].name())
        {
            return invalid("the mounts", "two mounts of one name");
        }
        check_guest_paths(mounts.iter().map(Declaration::guest_path)).context(DomainSnafu {
            what: "the mounts' guest paths",
        })?;
        // Two would be cut one after the other, so at two instants.
        let versioned = mounts
            .iter()
            .filter(|mount| mount.scratch().is_some_and(ScratchSpec::versioned))
            .count();
        if versioned > 1 {
            return invalid(
                "the mounts",
                "at most one disk that keeps versions: put what belongs together under one mount point",
            );
        }
        Ok(MountSet(mounts))
    }

    /// Merges a template's mounts with a request's: a name in both fails.
    pub fn merge(template: &[Declaration], request: &[Declaration]) -> Result<Self> {
        if let Some(clash) = request
            .iter()
            .find(|r| template.iter().any(|t| t.name() == r.name()))
        {
            return invalid(
                "the request's mounts",
                format!("mount `{}` is also the template's", clash.name()),
            );
        }
        // A template outlives a version.
        if template.iter().any(|mount| {
            mount
                .scratch()
                .is_some_and(|disk| disk.from_version.is_some())
        }) {
            return invalid("a template's mounts", "no disk that begins as a version");
        }
        MountSet::new(template.iter().chain(request).cloned().collect())
    }

    /// The mounts in name order.
    pub fn as_slice(&self) -> &[Declaration] {
        &self.0
    }

    /// The mounts in name order.
    pub fn iter(&self) -> std::slice::Iter<'_, Declaration> {
        self.0.iter()
    }

    /// The number of mounts.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the start has no mount.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The mount of `name`.
    pub fn get(&self, name: &MountName) -> Option<&Declaration> {
        self.0.iter().find(|d| d.name() == name)
    }

    /// The disk that keeps versions, where the start has one.
    pub fn versioned(&self) -> Option<&Declaration> {
        self.0
            .iter()
            .find(|mount| mount.scratch().is_some_and(ScratchSpec::versioned))
    }

    /// The scratch disks, in name order: the order of their drives.
    pub fn scratch(&self) -> impl Iterator<Item = &Declaration> {
        self.0.iter().filter(|d| d.kind() == SourceKind::Ephemeral)
    }

    /// The live mounts, in name order: the `i`-th is served at the gateway's port `2049 + i`.
    pub fn live(&self) -> impl Iterator<Item = &Declaration> {
        self.0.iter().filter(|d| d.kind() == SourceKind::Provider)
    }

    /// The live filesystems (virtio-fs), in name order.
    pub fn filesystems(&self) -> impl Iterator<Item = &Declaration> {
        self.0.iter().filter(|d| d.is_filesystem())
    }

    /// The in-band mounts.
    pub fn in_band(&self) -> impl Iterator<Item = &Declaration> {
        self.0.iter().filter(|d| d.kind() == SourceKind::InBand)
    }

    /// Whether a mount is a device: the set waits for the ledger's reconciliation.
    pub fn has_device_mount(&self) -> bool {
        self.0.iter().any(Declaration::is_device)
    }

    /// Whether a mount is a live mount.
    pub fn has_live_mount(&self) -> bool {
        self.live().next().is_some()
    }

    /// Whether the set forces a copy restore: a live filesystem needs guest memory shared at
    /// boot.
    pub fn forces_copy_restore(&self) -> bool {
        self.filesystems().next().is_some()
    }
}

impl<'a> IntoIterator for &'a MountSet {
    type Item = &'a Declaration;
    type IntoIter = std::slice::Iter<'a, Declaration>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

#[cfg(test)]
#[path = "declaration.test.rs"]
mod tests;

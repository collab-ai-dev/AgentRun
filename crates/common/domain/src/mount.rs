//! Mount slots: the live mounts a template version leaves for each create to bind, and the guest
//! path check every start's paths pass.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{DomainError, Result, invalid, invalid_member};
use crate::text::text_serde;

/// The most mount slots a template version declares.
pub const MOUNT_SLOTS_MAX: usize = 16;

/// The most bytes of a guest path.
pub const GUEST_PATH_MAX_BYTES: usize = 4_096;

/// The most bytes of a provider's volume name.
pub const VOLUME_MAX_BYTES: usize = 256;

/// The most bytes of a subpath of a provider's volume.
pub const SUBPATH_MAX_BYTES: usize = 512;

/// The unit a scratch disk is laid and charged in: a disk of any size takes whole GiB.
pub const SCRATCH_UNIT_BYTES: u64 = 1 << 30;

/// What scratch disks of these sizes, in bytes, charge the guest volume of their node, in MiB:
/// each rounded up to the whole GiB that a node lays it at. The API server asks placement for
/// this much beside the root, and a node charges its row the same. None where the sum does not
/// fit.
pub fn scratch_charge_mib(sizes: impl IntoIterator<Item = u64>) -> Option<u64> {
    sizes.into_iter().try_fold(0u64, |sum, bytes| {
        sum.checked_add(bytes.div_ceil(SCRATCH_UNIT_BYTES).checked_mul(1 << 10)?)
    })
}

/// What stands beside the root of a sandbox charges the guest volume of its node, in MiB: its
/// scratch and data disks of `sizes` bytes, each at the whole GiB that a node lays it at, and
/// the space of its disk versions, `versions_bytes`, rounded up to a MiB. The API server asks
/// placement for this much, and a node charges its row the same. None where the sum does not
/// fit.
pub fn beside_root_mib(
    sizes: impl IntoIterator<Item = u64>,
    versions_bytes: Option<u64>,
) -> Option<u64> {
    scratch_charge_mib(sizes)?.checked_add(versions_bytes.unwrap_or(0).div_ceil(1 << 20))
}

/// The guest directories no mount, export or toolkit path may be at, under or above: the
/// pseudo-filesystems, the agent's own state, and the kernel's files, which a guest that updates
/// itself writes.
pub const RESERVED_GUEST_PATHS: &[&str] = &[
    "/boot",
    "/dev",
    "/proc",
    "/sys",
    "/run/agentrun",
    "/run/agentrun-agent",
    "/run/agentrun-storage",
    "/run/agentrun-tools",
];

/// An absolute guest path below the root: 2 to 4,096 bytes, starting with `/`, with no empty,
/// `.` or `..` component, no trailing `/` and no NUL. A path has one spelling, so two paths name
/// one directory only when their texts are equal.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GuestPath(Box<str>);

impl GuestPath {
    /// Parses a guest path.
    pub fn parse(text: &str) -> Result<Self> {
        const WHAT: &str = "guest path";
        if text.len() < 2 || text.len() > GUEST_PATH_MAX_BYTES {
            return invalid(WHAT, "a path below the root is 2 to 4,096 bytes");
        }
        let Some(rest) = text.strip_prefix('/') else {
            return invalid(WHAT, "not absolute");
        };
        if text.contains('\0') {
            return invalid(WHAT, "holds a NUL byte");
        }
        for component in rest.split('/') {
            match component {
                "" => return invalid(WHAT, "an empty component or a trailing `/`"),
                "." | ".." => return invalid(WHAT, "a `.` or `..` component"),
                _ => {}
            }
        }
        Ok(GuestPath(text.into()))
    }

    /// The path as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether this path is `other` or lies under it.
    pub fn is_within(&self, other: &str) -> bool {
        match self.0.strip_prefix(other) {
            Some(rest) => rest.is_empty() || rest.starts_with('/'),
            None => false,
        }
    }

    /// Whether this path and `other` are equal or one lies under the other.
    pub fn overlaps(&self, other: &GuestPath) -> bool {
        self.is_within(&other.0) || other.is_within(&self.0)
    }

    /// Whether this path is at, under or above a reserved directory.
    pub fn is_reserved(&self) -> bool {
        RESERVED_GUEST_PATHS.iter().any(|reserved| {
            self.is_within(reserved)
                || reserved
                    .strip_prefix(&*self.0)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
    }
}

impl fmt::Display for GuestPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for GuestPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "GuestPath({})", self.0)
    }
}

impl FromStr for GuestPath {
    type Err = DomainError;

    fn from_str(text: &str) -> Result<Self> {
        GuestPath::parse(text)
    }
}

text_serde!(GuestPath);

/// The path check one start's guest paths pass (its toolkit mounts, its export path, its live
/// mounts and its version's mount slots): no path is reserved, and no two are equal or nested.
pub fn check_guest_paths<'a>(paths: impl IntoIterator<Item = &'a GuestPath>) -> Result<()> {
    let mut seen: Vec<&GuestPath> = Vec::new();
    for path in paths {
        if path.is_reserved() {
            return invalid("guest path", "at, under or above a reserved directory");
        }
        if seen.iter().any(|earlier| earlier.overlaps(path)) {
            return invalid("guest path", "two paths are equal or nested");
        }
        seen.push(path);
    }
    Ok(())
}

/// A mount slot's name: 1 to 32 characters of `[a-z0-9._-]`, the first and last a letter or
/// digit.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotName(Box<str>);

impl SlotName {
    /// Parses a slot name.
    pub fn parse(text: &str) -> Result<Self> {
        const WHAT: &str = "mount slot name";
        let b = text.as_bytes();
        if b.is_empty() || b.len() > 32 {
            return invalid(WHAT, "a name is 1 to 32 characters");
        }
        if !b
            .iter()
            .all(|&c| is_lower_alnum(c) || matches!(c, b'.' | b'_' | b'-'))
        {
            return invalid(WHAT, "a character is outside [a-z0-9._-]");
        }
        if !is_lower_alnum(b[0]) || !is_lower_alnum(b[b.len() - 1]) {
            return invalid(WHAT, "the first or last character is not a letter or digit");
        }
        Ok(SlotName(text.into()))
    }

    /// The name as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A live mount provider's name: 1 to 64 characters of `[a-z0-9.-]`, the first a letter or digit.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProviderName(Box<str>);

impl ProviderName {
    /// Parses a provider name.
    pub fn parse(text: &str) -> Result<Self> {
        const WHAT: &str = "provider name";
        let b = text.as_bytes();
        if b.is_empty() || b.len() > 64 {
            return invalid(WHAT, "a name is 1 to 64 characters");
        }
        if !b
            .iter()
            .all(|&c| is_lower_alnum(c) || matches!(c, b'.' | b'-'))
        {
            return invalid(WHAT, "a character is outside [a-z0-9.-]");
        }
        if !is_lower_alnum(b[0]) {
            return invalid(WHAT, "the first character is not a letter or digit");
        }
        Ok(ProviderName(text.into()))
    }

    /// The name as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A provider's volume: 1 to 256 bytes.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Volume(Box<str>);

impl Volume {
    /// Parses a volume name.
    pub fn parse(text: &str) -> Result<Self> {
        if text.is_empty() || text.len() > VOLUME_MAX_BYTES {
            return invalid("volume", "a volume is 1 to 256 bytes");
        }
        Ok(Volume(text.into()))
    }

    /// The volume as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Checks a subpath of a provider's volume: 1 to 512 bytes, relative, with no empty, `.` or `..`
/// component, no control character and no backslash. It begins the key of every object below it
/// and stands in listings and logs, which a line break or an escape would garble.
pub fn check_subpath(text: &str) -> Result<()> {
    const WHAT: &str = "subpath";
    if text.is_empty() || text.len() > SUBPATH_MAX_BYTES {
        return invalid(WHAT, "a subpath is 1 to 512 bytes");
    }
    if text
        .bytes()
        .any(|byte| byte.is_ascii_control() || byte == b'\\')
    {
        return invalid(
            WHAT,
            "a subpath holds no control character and no backslash",
        );
    }
    if text.split('/').any(|part| matches!(part, "" | "." | "..")) {
        return invalid(WHAT, "a subpath has an empty, `.` or `..` component");
    }
    Ok(())
}

fn is_lower_alnum(c: u8) -> bool {
    c.is_ascii_digit() || c.is_ascii_lowercase()
}

macro_rules! name_text {
    ($name:ident) => {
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

        impl FromStr for $name {
            type Err = DomainError;

            fn from_str(text: &str) -> Result<Self> {
                $name::parse(text)
            }
        }

        text_serde!($name);
    };
}

name_text!(SlotName);
name_text!(ProviderName);
name_text!(Volume);

/// The access a live mount gives the guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MountAccess {
    /// Reads only; served once per node to every sandbox that names the volume.
    ReadOnly,
    /// One writer: the session names its holder, so two sandboxes never share its server.
    Exclusive,
    /// Many writers; served once per node.
    SharedWrite,
}

impl MountAccess {
    /// The access's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            MountAccess::ReadOnly => "read_only",
            MountAccess::Exclusive => "exclusive",
            MountAccess::SharedWrite => "shared_write",
        }
    }

    /// Whether a create may ask `asked` of a slot of this access: the same access, or reads
    /// only.
    pub fn admits(self, asked: MountAccess) -> bool {
        asked == self || asked == MountAccess::ReadOnly
    }
}

impl fmt::Display for MountAccess {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A mount slot of a template version: a provider and an access, with the guest path and the
/// volume fixed where it names them. Every boot of the version places a read-only placeholder at
/// a fixed path. A required slot (the default) must be bound by each create.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "RawSlot", into = "RawSlot")]
pub struct MountSlot {
    name: SlotName,
    provider: ProviderName,
    access: MountAccess,
    guest_path: Option<GuestPath>,
    volume: Option<Volume>,
    required: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSlot {
    name: SlotName,
    provider: ProviderName,
    access: MountAccess,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    guest_path: Option<GuestPath>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    volume: Option<Volume>,
    #[serde(default = "default_required")]
    required: bool,
}

const fn default_required() -> bool {
    true
}

impl MountSlot {
    /// A slot of these fields.
    pub fn new(
        name: SlotName,
        provider: ProviderName,
        access: MountAccess,
        guest_path: Option<GuestPath>,
        volume: Option<Volume>,
        required: bool,
    ) -> Self {
        MountSlot {
            name,
            provider,
            access,
            guest_path,
            volume,
            required,
        }
    }

    /// The slot's name.
    pub fn name(&self) -> &SlotName {
        &self.name
    }

    /// The provider.
    pub fn provider(&self) -> &ProviderName {
        &self.provider
    }

    /// The most access a create may ask.
    pub const fn access(&self) -> MountAccess {
        self.access
    }

    /// The fixed guest path, where the slot fixes one.
    pub fn guest_path(&self) -> Option<&GuestPath> {
        self.guest_path.as_ref()
    }

    /// The fixed volume, where the slot fixes one.
    pub fn volume(&self) -> Option<&Volume> {
        self.volume.as_ref()
    }

    /// Whether each create must bind the slot.
    pub const fn required(&self) -> bool {
        self.required
    }

    /// Binds a create's mount of this slot's name: a fixed field may be repeated but not changed,
    /// an open one must be named, and the access is the slot's or reads only. What the slot
    /// always leaves open (subpath, credential, cache) is the caller's to carry.
    pub fn bind(&self, request: &SlotRequest) -> Result<BoundSlot> {
        const WHAT: &str = "mount of a slot";
        let name = self.name.as_str();
        if request.name != self.name {
            return invalid_member(WHAT, name, "the mount names another slot");
        }
        if request
            .provider
            .as_ref()
            .is_some_and(|provider| *provider != self.provider)
        {
            return invalid_member(WHAT, name, "another provider than the slot fixes");
        }
        let guest_path = fixed_or_open(
            &self.name,
            self.guest_path.as_ref(),
            request.guest_path.as_ref(),
            "another guest path than the slot fixes",
            "the slot leaves the guest path open and the mount names none",
        )?;
        let volume = fixed_or_open(
            &self.name,
            self.volume.as_ref(),
            request.volume.as_ref(),
            "another volume than the slot fixes",
            "the slot leaves the volume open and the mount names none",
        )?;
        let access = request.access.unwrap_or(self.access);
        if !self.access.admits(access) {
            return invalid_member(WHAT, name, "more access than the slot gives");
        }
        Ok(BoundSlot {
            name: self.name.clone(),
            provider: self.provider.clone(),
            access,
            guest_path,
            volume,
        })
    }
}

fn fixed_or_open<T: Clone + PartialEq>(
    slot: &SlotName,
    fixed: Option<&T>,
    asked: Option<&T>,
    changed: &'static str,
    missing: &'static str,
) -> Result<T> {
    match (fixed, asked) {
        (Some(fixed), Some(asked)) if fixed != asked => {
            invalid_member("mount of a slot", slot.as_str(), changed)
        }
        (Some(fixed), _) => Ok(fixed.clone()),
        (None, Some(asked)) => Ok(asked.clone()),
        (None, None) => invalid_member("mount of a slot", slot.as_str(), missing),
    }
}

impl From<RawSlot> for MountSlot {
    fn from(raw: RawSlot) -> Self {
        MountSlot::new(
            raw.name,
            raw.provider,
            raw.access,
            raw.guest_path,
            raw.volume,
            raw.required,
        )
    }
}

impl From<MountSlot> for RawSlot {
    fn from(slot: MountSlot) -> Self {
        RawSlot {
            name: slot.name,
            provider: slot.provider,
            access: slot.access,
            guest_path: slot.guest_path,
            volume: slot.volume,
            required: slot.required,
        }
    }
}

/// The slot fields of a create's live mount: the slot it binds, and the fields a slot may fix.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SlotRequest {
    /// The slot it binds.
    pub name: SlotName,
    /// The provider, where the mount repeats it.
    pub provider: Option<ProviderName>,
    /// The guest path, where the mount names one.
    pub guest_path: Option<GuestPath>,
    /// The volume, where the mount names one.
    pub volume: Option<Volume>,
    /// The access asked, where the mount asks one; absent is the slot's.
    pub access: Option<MountAccess>,
}

/// A create's mount bound to its slot: every field a live mount needs from the slot.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BoundSlot {
    name: SlotName,
    provider: ProviderName,
    access: MountAccess,
    guest_path: GuestPath,
    volume: Volume,
}

impl BoundSlot {
    /// The slot's name, also the mount's.
    pub fn name(&self) -> &SlotName {
        &self.name
    }

    /// The provider.
    pub fn provider(&self) -> &ProviderName {
        &self.provider
    }

    /// The access the mount gives.
    pub const fn access(&self) -> MountAccess {
        self.access
    }

    /// The guest path.
    pub fn guest_path(&self) -> &GuestPath {
        &self.guest_path
    }

    /// The volume.
    pub fn volume(&self) -> &Volume {
        &self.volume
    }
}

/// A template version's slots: at most 16, unique by name, their fixed guest paths passing the
/// path check (none reserved, no two equal or nested).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "Vec<MountSlot>", into = "Vec<MountSlot>")]
pub struct MountSlots(Vec<MountSlot>);

impl MountSlots {
    /// The slots, checked together.
    pub fn new(slots: Vec<MountSlot>) -> Result<Self> {
        if slots.len() > MOUNT_SLOTS_MAX {
            return invalid("mount_slots", "at most 16");
        }
        for (i, slot) in slots.iter().enumerate() {
            if slots[..i].iter().any(|earlier| earlier.name == slot.name) {
                return invalid("mount_slots", "two slots of one name");
            }
        }
        check_guest_paths(slots.iter().filter_map(MountSlot::guest_path))?;
        Ok(MountSlots(slots))
    }

    /// The slots, in their declared order.
    pub fn as_slice(&self) -> &[MountSlot] {
        &self.0
    }

    /// The slot of `name`.
    pub fn get(&self, name: &SlotName) -> Option<&MountSlot> {
        self.0.iter().find(|slot| slot.name == *name)
    }

    /// The fixed guest paths, where each boot places a read-only placeholder.
    pub fn placeholders(&self) -> impl Iterator<Item = &GuestPath> {
        self.0.iter().filter_map(MountSlot::guest_path)
    }

    /// Binds a create's live mounts: each names a slot once, and every required slot is bound.
    /// An unbound optional slot keeps its placeholder.
    pub fn bind(&self, requests: &[SlotRequest]) -> Result<Vec<BoundSlot>> {
        let mut bound: Vec<BoundSlot> = Vec::with_capacity(requests.len());
        for request in requests {
            let Some(slot) = self.get(&request.name) else {
                return invalid_member(
                    "mount of a slot",
                    request.name.as_str(),
                    "the version declares no slot of this name",
                );
            };
            if bound.iter().any(|b| b.name == request.name) {
                return invalid_member(
                    "mount of a slot",
                    request.name.as_str(),
                    "binds one slot twice",
                );
            }
            bound.push(slot.bind(request)?);
        }
        let open = |slot: &&MountSlot| !bound.iter().any(|b| b.name == slot.name);
        if let Some(slot) = self.0.iter().filter(|slot| slot.required).find(open) {
            return invalid_member(
                "mount of a slot",
                slot.name.as_str(),
                "a required slot is left unbound",
            );
        }
        Ok(bound)
    }
}

impl TryFrom<Vec<MountSlot>> for MountSlots {
    type Error = DomainError;

    fn try_from(slots: Vec<MountSlot>) -> Result<Self> {
        MountSlots::new(slots)
    }
}

impl From<MountSlots> for Vec<MountSlot> {
    fn from(slots: MountSlots) -> Self {
        slots.0
    }
}

#[cfg(test)]
#[path = "mount.test.rs"]
mod tests;

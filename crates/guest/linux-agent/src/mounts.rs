//! The guest-observed root mount, from `/proc/self/mountinfo`, as `Ready` reports it: the
//! root's transport, device, source, filesystem and flags, and an overlay root's EROFS lower
//! with its layer devices in order.

use agentrun_guest_wire::BootArguments;
use agentrun_guest_wire::boot::{STORAGE_LOWER, STORAGE_ROOT};
use agentrun_guest_wire::operations::{RootfsLowerState, RootfsState, RootfsTransport};

/// One line of `mountinfo`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MountLine {
    /// The mount's ID (0 where the line gives none).
    pub id: u64,
    /// Its parent's ID (0 where the line gives none).
    pub parent: u64,
    /// The mount point.
    pub point: String,
    /// The per-mount options.
    pub options: Vec<String>,
    /// The filesystem.
    pub filesystem: String,
    /// The source.
    pub source: String,
    /// The superblock's options.
    pub super_options: Vec<String>,
}

impl MountLine {
    fn read_only(&self) -> bool {
        self.options.iter().any(|option| option == "ro")
    }

    fn dax(&self) -> bool {
        self.super_options
            .iter()
            .chain(&self.options)
            .any(|option| option == "dax" || option == "dax=always")
    }
}

/// Undoes `mountinfo`'s octal escapes (`\040` for a space).
fn unescape(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\'
            && let Some(octal) = bytes.get(index + 1..index + 4)
            && octal.iter().all(|b| (b'0'..=b'7').contains(b))
        {
            let value = octal
                .iter()
                .fold(0u32, |value, digit| value * 8 + u32::from(digit - b'0'));
            out.push(u8::try_from(value).unwrap_or(b'?'));
            index += 4;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parses `mountinfo`; malformed lines are skipped.
pub fn parse_mountinfo(text: &str) -> Vec<MountLine> {
    text.lines()
        .filter_map(|line| {
            let (before, after) = line.split_once(" - ")?;
            let fields: Vec<&str> = before.split(' ').collect();
            let id = fields.first().and_then(|id| id.parse().ok()).unwrap_or(0);
            let parent = fields.get(1).and_then(|id| id.parse().ok()).unwrap_or(0);
            let point = unescape(fields.get(4)?);
            let options = fields.get(5)?.split(',').map(str::to_string).collect();
            let mut rest = after.split(' ');
            let filesystem = rest.next()?.to_string();
            let source = unescape(rest.next()?);
            let super_options = rest
                .next()
                .unwrap_or("")
                .split(',')
                .map(str::to_string)
                .collect();
            Some(MountLine {
                id,
                parent,
                point,
                options,
                filesystem,
                source,
                super_options,
            })
        })
        .collect()
}

/// The last mount at `point`: the one on top.
fn top<'a>(mounts: &'a [MountLine], point: &str) -> Option<&'a MountLine> {
    mounts.iter().rev().find(|mount| mount.point == point)
}

fn device_name(source: &str) -> String {
    source.strip_prefix("/dev/").unwrap_or(source).to_string()
}

/// The root `agentrun_root` names: its transport word, where it names one, and its device;
/// `None` for an empty argument.
fn root_argument(root: &str) -> Option<(Option<&str>, &str)> {
    if root.is_empty() {
        return None;
    }
    Some(match root.split_once(':') {
        Some((transport, device)) if !transport.starts_with('/') => (Some(transport), device),
        _ => (None, root),
    })
}

/// The device of the root's own disk, as a mount of it names it (`/dev/vdb`): a block device or
/// a whole disk. None where the root is no disk of this guest.
pub fn root_device(boot: &BootArguments) -> Option<String> {
    let device = match root_argument(&boot.root)? {
        (Some("block" | "whole_disk"), device) => device,
        (None, device) if device.starts_with("/dev/") => device,
        _ => return None,
    };
    Some(if device.starts_with("/dev/") {
        device.to_owned()
    } else {
        format!("/dev/{device}")
    })
}

/// The root's evidence. `held` says whether the kernel holds a layer device (an exclusive open
/// answers busy): only those are named.
pub fn rootfs(
    mounts: &[MountLine],
    boot: &BootArguments,
    held: impl Fn(&str) -> bool,
) -> RootfsState {
    let named = root_argument(&boot.root);
    let transport = match named {
        Some((Some("whole_disk"), _)) => RootfsTransport::WholeDisk,
        Some((Some("block"), _)) => RootfsTransport::Block,
        Some((Some(_), _)) => RootfsTransport::Unknown,
        Some((None, device)) if device.starts_with("/dev/") => RootfsTransport::Block,
        _ => RootfsTransport::Unknown,
    };
    let Some(root) = top(mounts, "/") else {
        return RootfsState {
            transport: RootfsTransport::Unknown,
            device: String::new(),
            source: String::new(),
            filesystem: String::new(),
            read_only: false,
            dax: false,
            lower: None,
        };
    };
    let device = match (named, top(mounts, STORAGE_ROOT)) {
        (_, Some(disk)) if root.filesystem == "overlay" => device_name(&disk.source),
        (Some((_, device)), _) => device_name(device),
        (None, _) => device_name(&root.source),
    };
    let lower = (root.filesystem == "overlay")
        .then(|| top(mounts, STORAGE_LOWER))
        .flatten()
        .map(|lower| RootfsLowerState {
            device: device_name(&lower.source),
            devices: boot
                .lower_devices
                .iter()
                .filter(|device| held(device))
                .map(|device| device_name(device))
                .collect(),
            filesystem: lower.filesystem.clone(),
            read_only: lower.read_only(),
            dax: lower.dax(),
        });
    RootfsState {
        transport,
        device,
        source: root.source.clone(),
        filesystem: root.filesystem.clone(),
        read_only: root.read_only(),
        dax: root.dax(),
        lower,
    }
}

/// Whether the kernel holds a block device: an exclusive open answers busy.
#[cfg(target_os = "linux")]
pub fn held_by_kernel(device: &str) -> bool {
    use rustix::fs::{Mode, OFlags, open};

    matches!(
        open(
            device,
            OFlags::RDONLY | OFlags::EXCL | OFlags::CLOEXEC,
            Mode::empty()
        ),
        Err(rustix::io::Errno::BUSY)
    )
}

/// Whether the kernel holds a block device: this system has none.
#[cfg(not(target_os = "linux"))]
pub fn held_by_kernel(_device: &str) -> bool {
    false
}

#[cfg(test)]
#[path = "mounts.test.rs"]
mod tests;

//! A TAP's counters, read from the host's side.
//!
//! The kernel states each link's counters as files of a sysfs of the link's namespace. A
//! [`LinkView`] holds such a sysfs by one descriptor, attached in no mount namespace: any thread
//! reads the four statistics files of a link through it, entering no namespace and taking no lock
//! another process holds. The four reads are not atomic together.

use std::os::fd::OwnedFd;

use rustix::fs::{Mode, OFlags};
use snafu::{IntoError as _, ResultExt as _};

use crate::admission::LinkCounters;
use crate::error::{Result, SystemSnafu};
use crate::exchange::ENOENT;
use crate::names::IfName;

/// The longest value a statistics file states: a 64-bit number and its newline.
const VALUE_BYTES: usize = 24;

/// A read-only view of the links of one network namespace.
#[derive(Debug)]
pub struct LinkView {
    root: OwnedFd,
}

impl LinkView {
    /// The view whose sysfs root is `root`.
    pub fn over(root: OwnedFd) -> Self {
        LinkView { root }
    }

    /// A view of the namespace the calling thread is in: a sysfs of its own, read-only, mounted
    /// nowhere.
    #[cfg(target_os = "linux")]
    pub fn of_current_namespace() -> Result<Self> {
        use rustix::mount::{
            FsMountFlags, FsOpenFlags, MountAttrFlags, fsconfig_create, fsmount, fsopen,
        };
        let what = "opening a view of the namespace's links";
        let made = fsopen("sysfs", FsOpenFlags::FSOPEN_CLOEXEC).and_then(|context| {
            fsconfig_create(&context)?;
            fsmount(
                &context,
                FsMountFlags::FSMOUNT_CLOEXEC,
                MountAttrFlags::MOUNT_ATTR_RDONLY
                    | MountAttrFlags::MOUNT_ATTR_NOSUID
                    | MountAttrFlags::MOUNT_ATTR_NODEV
                    | MountAttrFlags::MOUNT_ATTR_NOEXEC,
            )
        });
        made.map(LinkView::over)
            .map_err(|errno| SystemSnafu { what }.into_error(errno.into()))
    }

    /// The namespace's links with their indexes. One no [`IfName`] can hold is left out, and one
    /// that went meanwhile.
    pub fn links(&self) -> Result<Vec<(IfName, u32)>> {
        let index = |name: IfName| {
            let index = self.number(
                &format!("class/net/{name}/ifindex"),
                "reading a link's index",
            );
            match index {
                Ok(index) => u32::try_from(index).ok().map(|index| Ok((name, index))),
                Err(error) if error.os_error() == Some(ENOENT) => None,
                Err(error) => Some(Err(error)),
            }
        };
        self.names()?.into_iter().filter_map(index).collect()
    }

    fn names(&self) -> Result<Vec<IfName>> {
        let what = "listing the namespace's links";
        let links = rustix::fs::openat(
            &self.root,
            "class/net",
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .and_then(rustix::fs::Dir::new)
        .map_err(std::io::Error::from)
        .context(SystemSnafu { what })?;
        let mut names = Vec::new();
        for link in links {
            let link = link
                .map_err(std::io::Error::from)
                .context(SystemSnafu { what })?;
            let name = link.file_name().to_str().ok();
            names.extend(
                name.filter(|name| !matches!(*name, "." | ".."))
                    .and_then(|name| IfName::new(name).ok()),
            );
        }
        Ok(names)
    }

    /// The counters of link `name` now.
    pub fn counters(&self, name: &IfName) -> Result<LinkCounters> {
        Ok(LinkCounters {
            rx_bytes: self.statistic(name, "rx_bytes")?,
            rx_packets: self.statistic(name, "rx_packets")?,
            tx_bytes: self.statistic(name, "tx_bytes")?,
            tx_packets: self.statistic(name, "tx_packets")?,
        })
    }

    fn statistic(&self, link: &IfName, name: &'static str) -> Result<u64> {
        // The link's name is one path component, as every interface name is.
        let path = format!("class/net/{link}/statistics/{name}");
        self.number(&path, "reading a link's counter")
    }

    fn number(&self, path: &str, what: &'static str) -> Result<u64> {
        let flags = OFlags::RDONLY | OFlags::CLOEXEC;
        let mut value = [0u8; VALUE_BYTES];
        let read = rustix::fs::openat(&self.root, path, flags, Mode::empty())
            .and_then(|file| rustix::io::read(&file, &mut value))
            .map_err(std::io::Error::from)
            .context(SystemSnafu { what })?;
        std::str::from_utf8(&value[..read])
            .ok()
            .and_then(|text| text.trim_end().parse().ok())
            .ok_or_else(|| {
                SystemSnafu { what }.into_error(std::io::Error::other("its value is not a number"))
            })
    }
}

#[cfg(test)]
#[path = "statistics.test.rs"]
mod tests;

//! A real descriptor of the sentry: its number, the real file that owns it, and the holds that
//! keep the number with no access to the file.
//!
//! Three objects, each a counted reference:
//!
//! - [`FdNumber`] owns the number and closes it at its last reference's drop.
//! - The real file ([`HostFd`]'s shared part) owns one reference of the number for every open
//!   file that names it. When its last owner drops while a hold still names the number, the
//!   number is **retired**: the host puts its placeholder on it in one step, so the number is
//!   never free while a thread holds it.
//! - A [`NumberHold`] keeps the number alone; the last hold's drop frees the placeholder.

use std::fmt;
use std::sync::Arc;

use super::Host;

/// A real descriptor's number, which closes at its last reference's drop.
pub struct FdNumber {
    fd: i32,
    host: Arc<dyn Host>,
}

impl FdNumber {
    pub fn fd(&self) -> i32 {
        self.fd
    }

    /// The host that closes it.
    pub fn host(&self) -> &Arc<dyn Host> {
        &self.host
    }
}

impl Drop for FdNumber {
    fn drop(&mut self) {
        self.host.close(self.fd);
    }
}

impl fmt::Debug for FdNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("FdNumber").field(&self.fd).finish()
    }
}

/// The owner of a real number: shared by every open file that names it.
pub struct RealFile {
    number: Arc<FdNumber>,
}

impl RealFile {
    /// The raw number.
    pub fn raw(&self) -> i32 {
        self.number.fd
    }

    /// The holds of the number besides this owner's own reference.
    pub fn holds(&self) -> usize {
        Arc::strong_count(&self.number) - 1
    }
}

impl Drop for RealFile {
    fn drop(&mut self) {
        // A hold remains: the file closes now and the placeholder takes the number. The number's
        // own drop, at the last hold, then closes the placeholder's copy.
        if Arc::strong_count(&self.number) > 1 {
            self.number.host.retire(self.number.fd);
        }
    }
}

impl fmt::Debug for RealFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("RealFile").field(&self.number.fd).finish()
    }
}

/// A real descriptor: a counted reference to the real file that owns its number. A raw `i32`
/// crosses the platform boundary; inside the core every real descriptor is one of these.
#[derive(Clone, Debug)]
pub struct HostFd {
    file: Arc<RealFile>,
}

impl HostFd {
    /// Takes ownership of a descriptor the host made.
    pub fn new(fd: i32, host: Arc<dyn Host>) -> HostFd {
        HostFd {
            file: Arc::new(RealFile {
                number: Arc::new(FdNumber { fd, host }),
            }),
        }
    }

    /// The raw number, for a platform call.
    pub fn raw(&self) -> i32 {
        self.file.number.fd
    }

    /// The shared number, whose count shows the holds of the number.
    pub fn number(&self) -> &Arc<FdNumber> {
        &self.file.number
    }

    /// A hold of the number, with no access to the file.
    pub fn hold(&self) -> NumberHold {
        NumberHold {
            number: Arc::clone(&self.file.number),
        }
    }

    /// The owners of the real file: one for each `HostFd` of it.
    pub fn owners(&self) -> usize {
        Arc::strong_count(&self.file)
    }

    /// The holds of the number.
    pub fn holds(&self) -> usize {
        self.file.holds()
    }

    /// Whether two descriptors own the same real file.
    pub fn same(&self, other: &HostFd) -> bool {
        Arc::ptr_eq(&self.file, &other.file)
    }

    /// Decides in one step whether this is the last owner of the real file: the real file itself
    /// when it is, else this descriptor back. A thread that took another owner between a look at
    /// the counts and this call makes it answer "not the last".
    pub fn into_last(self) -> Result<RealFile, HostFd> {
        Arc::try_unwrap(self.file).map_err(|file| HostFd { file })
    }
}

/// A hold of a number: keeps the number taken with no access to its file.
#[derive(Clone)]
pub struct NumberHold {
    number: Arc<FdNumber>,
}

impl NumberHold {
    /// The held number.
    pub fn raw(&self) -> i32 {
        self.number.fd
    }

    /// Whether this hold names `fd`'s number.
    pub fn names(&self, fd: &HostFd) -> bool {
        Arc::ptr_eq(&self.number, fd.number())
    }
}

impl fmt::Debug for NumberHold {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("NumberHold").field(&self.number.fd).finish()
    }
}

#[cfg(test)]
#[path = "fd.test.rs"]
mod tests;

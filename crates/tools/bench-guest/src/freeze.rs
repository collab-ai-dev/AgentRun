//! A filesystem that stands still for a time, as the one under a guest whose disk is captured, or
//! whose origin does not answer.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;

use crate::error::{ArgumentsSnafu, Result};

/// What stands still.
#[derive(Debug, Serialize)]
pub struct Frozen<'a> {
    /// The directory it was named by.
    pub frozen: &'a Path,
}

/// Freezes the filesystem of the first of `places` that takes it (an overlay does not), tells
/// `say` of it, and lets it go on after `held`.
pub fn run(
    places: &[PathBuf],
    held: Duration,
    say: impl FnOnce(&Frozen<'_>) -> Result<()>,
) -> Result<()> {
    let mut refused = Vec::new();
    for place in places {
        match kernel::Still::of(place) {
            // It goes on as this arm ends.
            Ok(_still) => {
                let said = say(&Frozen { frozen: place });
                std::thread::sleep(held);
                return said;
            }
            Err(error) => refused.push(format!("{}: {error}", place.display())),
        }
    }
    ArgumentsSnafu {
        reason: format!("no filesystem froze: {}", refused.join("; ")),
    }
    .fail()
}

#[cfg(target_os = "linux")]
mod kernel {
    use std::fs::File;
    use std::io;
    use std::path::Path;

    use rustix::ioctl::NoArg;

    /// `_IOWR('X', 119, int)`.
    const FIFREEZE: u32 = 0xC004_5877;
    /// `_IOWR('X', 120, int)`.
    const FITHAW: u32 = 0xC004_5878;

    /// A frozen filesystem, which goes on when this is dropped.
    pub struct Still(File);

    impl Still {
        #[allow(unsafe_code)]
        pub fn of(place: &Path) -> io::Result<Self> {
            let directory = File::open(place)?;
            // SAFETY: the descriptor is open for the call's length, and FIFREEZE reads nothing
            // from its argument, which is null.
            unsafe { rustix::ioctl::ioctl(&directory, NoArg::<FIFREEZE>::new()) }?;
            Ok(Still(directory))
        }
    }

    impl Drop for Still {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            // SAFETY: as of FIFREEZE above.
            let _ = unsafe { rustix::ioctl::ioctl(&self.0, NoArg::<FITHAW>::new()) };
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod kernel {
    use std::io;
    use std::path::Path;

    pub struct Still;

    impl Still {
        /// This system has no such call.
        pub fn of(_place: &Path) -> io::Result<Self> {
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

#[cfg(test)]
#[path = "freeze.test.rs"]
mod tests;

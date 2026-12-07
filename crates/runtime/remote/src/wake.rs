//! A wake of a records directory: on Linux, an inotify watch that answers once one of the files
//! it is told of is written or renamed into the directory. Elsewhere, or where the watch cannot
//! be made, it never answers, and the caller's own tick is the only reload.

use std::path::Path;

/// A watch of some files of one directory.
#[derive(Debug)]
pub struct DirWake {
    #[cfg(target_os = "linux")]
    watch: Option<linux::Watch>,
}

impl DirWake {
    /// A watch of the files `names` in `dir`; a watch that cannot be made is logged and never
    /// answers.
    pub fn new(dir: &Path, names: &[&str]) -> Self {
        #[cfg(target_os = "linux")]
        {
            let watch = match linux::Watch::new(dir, names) {
                Ok(watch) => Some(watch),
                Err(error) => {
                    tracing::warn!(dir = %dir.display(), %error, "the records' directory is not watched: they are reloaded on the tick alone");
                    None
                }
            };
            DirWake { watch }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (dir, names);
            DirWake {}
        }
    }

    /// Whether the watch stands.
    pub fn watches(&self) -> bool {
        #[cfg(target_os = "linux")]
        {
            self.watch.is_some()
        }
        #[cfg(not(target_os = "linux"))]
        {
            false
        }
    }

    /// Answers once one of the files is written or renamed in, after the events waiting are
    /// read; never where no watch stands. A watch that fails is dropped.
    pub async fn woken(&mut self) {
        #[cfg(target_os = "linux")]
        {
            if let Some(watch) = &self.watch {
                match watch.woken().await {
                    Ok(()) => return,
                    Err(error) => {
                        tracing::warn!(%error, "the records' watch failed: they are reloaded on the tick alone");
                        self.watch = None;
                    }
                }
            }
        }
        std::future::pending::<()>().await;
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::mem::MaybeUninit;
    use std::os::fd::OwnedFd;
    use std::path::Path;

    use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};
    use rustix::io::Errno;
    use tokio::io::unix::AsyncFd;

    /// An inotify watch of one directory.
    #[derive(Debug)]
    pub(super) struct Watch {
        fd: AsyncFd<OwnedFd>,
        names: Vec<Vec<u8>>,
    }

    impl Watch {
        pub(super) fn new(dir: &Path, names: &[&str]) -> std::io::Result<Self> {
            let fd = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;
            inotify::add_watch(
                &fd,
                dir,
                WatchFlags::CLOSE_WRITE | WatchFlags::MOVED_TO | WatchFlags::ONLYDIR,
            )?;
            Ok(Watch {
                fd: agentrun_uffd_sys::register_readable_fd(fd)?,
                names: names.iter().map(|name| name.as_bytes().to_vec()).collect(),
            })
        }

        /// Waits for an event of one of the files, reading every event that waits.
        pub(super) async fn woken(&self) -> std::io::Result<()> {
            let mut buf = [MaybeUninit::<u8>::uninit(); 4096];
            loop {
                let mut guard = self.fd.readable().await?;
                let mut named = false;
                let mut reader = inotify::Reader::new(self.fd.get_ref(), &mut buf);
                loop {
                    match reader.next() {
                        Ok(event) => {
                            if event.events().contains(ReadFlags::QUEUE_OVERFLOW) {
                                named = true;
                            }
                            if let Some(name) = event.file_name()
                                && self.names.iter().any(|known| known == name.to_bytes())
                            {
                                named = true;
                            }
                        }
                        Err(Errno::INTR) => {}
                        Err(Errno::AGAIN) => {
                            guard.clear_ready();
                            break;
                        }
                        Err(errno) => return Err(errno.into()),
                    }
                }
                if named {
                    return Ok(());
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "wake.test.rs"]
mod tests;

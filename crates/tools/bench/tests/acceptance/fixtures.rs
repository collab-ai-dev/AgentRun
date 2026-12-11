//! Host fixtures of the real bodies: a loop filesystem of its own size, filled to a fraction.
//!
//! Declare a [`LoopFs`] before the node that uses it, so the node drops first and the unmount
//! is not left lazy.

use std::path::{Path, PathBuf};
use std::process::Command;

use parking_lot::Mutex;

use crate::runner::Outcome;

/// Every live fixture's mount point and image, for the leftovers sweep.
static HELD: Mutex<Vec<(PathBuf, PathBuf)>> = Mutex::new(Vec::new());

/// The filesystem a [`LoopFs`] is formatted with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsKind {
    Ext4,
    /// XFS with reflinks, for a data directory whose copies share extents.
    #[allow(dead_code)]
    Xfs,
}

/// A sparse image, formatted and loop-mounted.
pub struct LoopFs {
    pub mount: PathBuf,
    image: PathBuf,
    ballast: usize,
}

fn run(program: &str, args: &[&str]) -> Outcome {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{program} {args:?}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

fn unmount(mount: &Path, image: &Path) {
    let at = mount.display().to_string();
    if run("umount", &[&at]).is_err() {
        let _ = run("umount", &["-l", &at]);
    }
    let _ = std::fs::remove_dir(mount);
    let _ = std::fs::remove_file(image);
}

/// Unmounts and removes every fixture a scenario left.
pub fn remove_leftovers() {
    for (mount, image) in HELD.lock().drain(..) {
        unmount(&mount, &image);
    }
}

/// A filesystem's statvfs numbers: blocks, free blocks, available blocks, fragment size.
fn statvfs(path: &Path) -> Result<(u64, u64, u64, u64), String> {
    let stat = rustix::fs::statvfs(path).map_err(|e| format!("statvfs {}: {e}", path.display()))?;
    Ok((stat.f_blocks, stat.f_bfree, stat.f_bavail, stat.f_frsize))
}

impl LoopFs {
    /// A `mib` MiB filesystem of `kind` at `dir/<name>`, its image `dir/<name>.img`.
    pub fn new(dir: &Path, name: &str, mib: u64, kind: FsKind) -> Result<LoopFs, String> {
        crate::real::needs_real("a loop filesystem is mounted on a real host")?;
        let image = dir.join(format!("{name}.img"));
        let mount = dir.join(name);
        std::fs::File::create(&image)
            .and_then(|file| file.set_len(mib << 20))
            .map_err(|e| format!("{}: {e}", image.display()))?;
        let at = image.display().to_string();
        match kind {
            FsKind::Ext4 => run("mkfs.ext4", &["-q", "-F", &at])?,
            FsKind::Xfs => run("mkfs.xfs", &["-q", "-f", "-m", "reflink=1", &at])?,
        }
        std::fs::create_dir_all(&mount).map_err(|e| format!("{}: {e}", mount.display()))?;
        let point = mount.display().to_string();
        run("mount", &["-o", "loop,noatime", &at, &point])?;
        HELD.lock().push((mount.clone(), image.clone()));
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&mount, std::fs::Permissions::from_mode(0o1777))
            .map_err(|e| format!("{}: {e}", mount.display()))?;
        Ok(LoopFs {
            mount,
            image,
            ballast: 0,
        })
    }

    /// The fraction of the filesystem in use, as `df` reads it.
    pub fn used(&self) -> Result<f64, String> {
        let (blocks, free, available, _) = statvfs(&self.mount)?;
        let used = blocks.saturating_sub(free) as f64;
        Ok(used / (used + available as f64).max(1.0))
    }

    /// Fills the filesystem to `fraction` with one ballast file; 0 removes it.
    pub fn fill_to(&self, fraction: f64) -> Outcome {
        let ballast = self.mount.join(".ballast");
        if fraction <= 0.0 {
            let _ = std::fs::remove_file(&ballast);
            return run("sync", &["-f", &self.mount.display().to_string()]);
        }
        for _ in 0..8 {
            let used = self.used()?;
            if (used - fraction).abs() < 0.005 {
                return Ok(());
            }
            let (blocks, free, available, size) = statvfs(&self.mount)?;
            let total = (blocks.saturating_sub(free) + available) * size;
            let held = std::fs::metadata(&ballast).map_or(0, |meta| meta.len());
            let delta = (fraction - used) * total as f64;
            let wanted = (held as f64 + delta).max(0.0) as u64;
            let _ = std::fs::remove_file(&ballast);
            if wanted > 0 {
                run(
                    "fallocate",
                    &["-l", &wanted.to_string(), &ballast.display().to_string()],
                )?;
            }
            run("sync", &["-f", &self.mount.display().to_string()])?;
        }
        let used = self.used()?;
        if (used - fraction).abs() < 0.01 {
            Ok(())
        } else {
            Err(format!("the filesystem holds {used:.3}, not {fraction:.3}"))
        }
    }

    /// Fills the filesystem until an allocation fails; answers the bytes left available.
    pub fn fill_full(&mut self) -> Result<u64, String> {
        for piece in [64u64 << 20, 1 << 20, 4096] {
            loop {
                let path = self.mount.join(format!(".ballast-{}", self.ballast));
                if run(
                    "fallocate",
                    &["-l", &piece.to_string(), &path.display().to_string()],
                )
                .is_err()
                {
                    let _ = std::fs::remove_file(&path);
                    break;
                }
                self.ballast += 1;
            }
        }
        let (_, _, available, size) = statvfs(&self.mount)?;
        Ok(available * size)
    }

    /// Removes every ballast.
    pub fn empty(&mut self) -> Outcome {
        if let Ok(dir) = std::fs::read_dir(&self.mount) {
            for entry in dir.flatten() {
                if entry.file_name().to_string_lossy().starts_with(".ballast") {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        self.ballast = 0;
        run("sync", &["-f", &self.mount.display().to_string()])
    }

    /// The filesystem as the node's disk guard reads it: bytes used and bytes in all.
    pub fn guard_bytes(&self) -> Result<(u64, u64), String> {
        let (blocks, _, available, size) = statvfs(&self.mount)?;
        let total = blocks * size;
        Ok((total.saturating_sub(available * size), total))
    }
}

impl Drop for LoopFs {
    fn drop(&mut self) {
        HELD.lock().retain(|(mount, _)| mount != &self.mount);
        unmount(&self.mount, &self.image);
    }
}

//! The writable disk: one sparse ext4 image holding `upper/`, `work/` and `direct/`.
//!
//! `upper/` carries the image root's attributes (overlayfs shows the upper directory as the
//! guest's `/`), `work/` is the overlay's work directory, and each direct subtree is an empty
//! directory under `direct/` with its own owner and mode, bind-mounted over the same path of
//! the guest's tree. `mkfs.ext4 -d` builds the image from that tree with the inode tables marked
//! zeroed and the journal not written, so the image stays sparse.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime};

use snafu::ResultExt;

use crate::error::{IoSnafu, Result, bad_input};
use crate::ext4::Ext4Superblock;
use crate::tree::Metadata;

/// The directories at the top of a writable disk's tree.
pub const UPPER_TREE_DIRS: [&str; 3] = ["direct", "upper", "work"];
/// The smallest writable disk.
const MIN_DISK_BYTES: u64 = 16 << 20;

/// A writable disk to build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpperDisk {
    /// The image's size: whole 4,096-byte blocks.
    pub size: u64,
    /// The attributes of `upper/`: the image root's.
    pub root: Metadata,
    /// The direct subtrees, ascending, each with the attributes of its directory.
    pub direct: Vec<(String, Metadata)>,
    /// The filesystem UUID, also its directory hash seed.
    pub uuid: [u8; 16],
}

/// The `mkfs.ext4` command that builds the disk `image` (an existing file of the disk's size)
/// from `tree`: 4,096-byte blocks, inode tables marked zeroed rather than written, the
/// journal not zeroed, and the UUID and hash seed fixed so one tree makes one image.
pub fn mkfs_ext4_command(tree: &Path, image: &Path, uuid: &[u8; 16], time: i64) -> Command {
    let uuid = crate::erofs::uuid_text(uuid);
    let mut command = Command::new("mkfs.ext4");
    let extended: OsString =
        format!("lazy_itable_init=0,lazy_journal_init=1,hash_seed={uuid}").into();
    command
        .arg("-q")
        .arg("-F")
        .args(["-t", "ext4", "-b", "4096"])
        .arg("-U")
        .arg(&uuid)
        .arg("-E")
        .arg(extended)
        .arg("-d")
        .arg(tree)
        .arg(image)
        .env("E2FSPROGS_FAKE_TIME", time.max(1).to_string());
    command
}

impl UpperDisk {
    /// Checks the disk's size and direct subtrees.
    pub fn validate(&self) -> Result<()> {
        if !self.size.is_multiple_of(4096) || self.size < MIN_DISK_BYTES {
            return bad_input(format!(
                "a disk size of {} bytes: whole 4,096-byte blocks and at least 16 MiB",
                self.size
            ));
        }
        let paths: Vec<String> = self.direct.iter().map(|(p, _)| p.clone()).collect();
        agentrun_artifact_format::check_direct(&paths).map_err(|error| {
            crate::error::InputSnafu {
                detail: format!("direct subtrees: {error}"),
            }
            .build()
        })?;
        Ok(())
    }

    /// Lays the disk's tree out in `dir`, which must not exist: `upper/` with the root's
    /// attributes, `work/`, and `direct/<path>` for each direct subtree with its attributes.
    /// The directories a guest never sees (the tree's own, `work/`, `direct/` and the parents
    /// of each subtree) keep the builder's owner. With `set_owners`, the others take their
    /// owners where they differ from the builder's (which needs privilege, as `mkfs.ext4 -d`
    /// copies them into the disk); without it, a tree for a disk built elsewhere keeps the
    /// builder's.
    pub fn lay_out(&self, dir: &Path, set_owners: bool) -> Result<()> {
        self.validate()?;
        let plain = Metadata::with_mode(0o755);
        make_dir(dir, &plain, false)?;
        let mut made: Vec<(std::path::PathBuf, Metadata)> = Vec::new();
        let upper = dir.join("upper");
        make_dir(&upper, &self.root, set_owners)?;
        made.push((upper, self.root.clone()));
        for name in ["work", "direct"] {
            let path = dir.join(name);
            make_dir(&path, &plain, false)?;
            made.push((path, plain.clone()));
        }
        let direct = dir.join("direct");
        for (path, meta) in &self.direct {
            let mut at = direct.clone();
            let parts: Vec<&str> = path.trim_start_matches('/').split('/').collect();
            for (i, part) in parts.iter().enumerate() {
                at.push(part);
                let leaf = i + 1 == parts.len();
                if !leaf && at.exists() {
                    continue;
                }
                let attrs = if leaf { meta.clone() } else { plain.clone() };
                make_dir(&at, &attrs, leaf && set_owners)?;
                made.push((at.clone(), attrs));
            }
        }
        // Times last, deepest first: making an entry changes its parent's.
        made.sort_by(|a, b| b.0.cmp(&a.0));
        for (path, meta) in made {
            set_time(&path, &meta)?;
        }
        set_time(dir, &plain)
    }

    /// Builds the disk image at `out` (a new file) from the tree laid out in `tree` with
    /// `mkfs.ext4`, reads its superblock back and checks it is a template's writable disk.
    #[cfg(target_os = "linux")]
    pub fn build(&self, tree: &Path, out: &Path) -> Result<Ext4Superblock> {
        self.validate()?;
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(out)
            .context(IoSnafu {
                action: "create the writable disk",
                path: out,
            })?;
        file.set_len(self.size).context(IoSnafu {
            action: "size the writable disk",
            path: out,
        })?;
        drop(file);
        let output = mkfs_ext4_command(tree, out, &self.uuid, self.root.mtime)
            .output()
            .context(IoSnafu {
                action: "run mkfs.ext4 for",
                path: out,
            })?;
        if !output.status.success() {
            return crate::error::CommandSnafu {
                program: "mkfs.ext4",
                status: output.status.to_string(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            }
            .fail();
        }
        let superblock = read_ext4_superblock(out)?;
        superblock.check_template()?;
        Ok(superblock)
    }

    /// Building a writable disk runs `mkfs.ext4`, which this builder drives only on Linux.
    #[cfg(not(target_os = "linux"))]
    pub fn build(&self, _tree: &Path, _out: &Path) -> Result<Ext4Superblock> {
        self.validate()?;
        crate::error::UnsupportedSnafu {
            what: "building a writable disk with mkfs.ext4",
        }
        .fail()
    }
}

/// Builds a writable disk of `size` bytes at `out` (a new file) from `stream`, a tar stream of
/// the disk's tree (`upper/`, `work/` and `direct/`, as a layer from a sandbox writes it, each
/// entry's owner taken from its header), with `mkfs.ext4 -d`, which reads a tar stream since
/// e2fsprogs 1.47.1; reads its superblock back and checks it is a template's writable disk.
#[cfg(target_os = "linux")]
pub fn build_disk_from_stream(
    stream: &Path,
    out: &Path,
    size: u64,
    uuid: &[u8; 16],
    time: i64,
) -> Result<Ext4Superblock> {
    if !size.is_multiple_of(4096) || size < MIN_DISK_BYTES {
        return bad_input(format!(
            "a disk size of {size} bytes: whole 4,096-byte blocks and at least 16 MiB"
        ));
    }
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(out)
        .context(IoSnafu {
            action: "create the writable disk",
            path: out,
        })?;
    file.set_len(size).context(IoSnafu {
        action: "size the writable disk",
        path: out,
    })?;
    drop(file);
    let output = mkfs_ext4_command(stream, out, uuid, time)
        .output()
        .context(IoSnafu {
            action: "run mkfs.ext4 for",
            path: out,
        })?;
    if !output.status.success() {
        return crate::error::CommandSnafu {
            program: "mkfs.ext4",
            status: output.status.to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
        .fail();
    }
    let superblock = read_ext4_superblock(out)?;
    superblock.check_template()?;
    Ok(superblock)
}

/// Proves that this host's `mkfs.ext4` populates a filesystem from a tar stream, which
/// [`build_disk_from_stream`] needs and e2fsprogs does from 1.47.1 when built with libarchive: a
/// smallest disk built from a stream of one directory, both under `dir` and removed after.
#[cfg(target_os = "linux")]
pub fn check_stream_builder(dir: &Path) -> Result<()> {
    let stream = dir.join("mkfs-probe.tar");
    let image = dir.join("mkfs-probe.img");
    let outcome = probe_stream_builder(&stream, &image);
    let _ = fs::remove_file(&stream);
    let _ = fs::remove_file(&image);
    outcome
}

#[cfg(target_os = "linux")]
fn probe_stream_builder(stream: &Path, image: &Path) -> Result<()> {
    let written = IoSnafu {
        action: "write the disk builder's probe",
        path: stream,
    };
    let mut archive = tar::Builder::new(fs::File::create(stream).context(written)?);
    let mut header = tar::Header::new_ustar();
    header.set_entry_type(tar::EntryType::Directory);
    header.set_mode(0o755);
    header.set_size(0);
    archive
        .append_data(&mut header, "probe", std::io::empty())
        .context(written)?;
    archive.finish().context(written)?;
    drop(archive);
    let sized = IoSnafu {
        action: "size the disk builder's probe",
        path: image,
    };
    let disk = fs::File::create(image).context(sized)?;
    disk.set_len(MIN_DISK_BYTES).context(sized)?;
    drop(disk);
    let output = mkfs_ext4_command(stream, image, &[0x11; 16], 1)
        .output()
        .context(IoSnafu {
            action: "run mkfs.ext4 for",
            path: image,
        })?;
    if !output.status.success() {
        return crate::error::CommandSnafu {
            program: "mkfs.ext4",
            status: output.status.to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
        .fail();
    }
    Ok(())
}

/// Proving the disk builder runs `mkfs.ext4`, which this builder drives only on Linux.
#[cfg(not(target_os = "linux"))]
pub fn check_stream_builder(_dir: &Path) -> Result<()> {
    crate::error::UnsupportedSnafu {
        what: "building a writable disk with mkfs.ext4",
    }
    .fail()
}

/// Building a writable disk runs `mkfs.ext4`, which this builder drives only on Linux.
#[cfg(not(target_os = "linux"))]
pub fn build_disk_from_stream(
    _stream: &Path,
    _out: &Path,
    _size: u64,
    _uuid: &[u8; 16],
    _time: i64,
) -> Result<Ext4Superblock> {
    crate::error::UnsupportedSnafu {
        what: "building a writable disk with mkfs.ext4",
    }
    .fail()
}

/// Reads the ext4 superblock of the image at `path`.
pub fn read_ext4_superblock(path: &Path) -> Result<Ext4Superblock> {
    use std::os::unix::fs::FileExt;
    let file = fs::File::open(path).context(IoSnafu {
        action: "open the writable disk",
        path,
    })?;
    let mut raw = vec![0u8; 1024];
    file.read_exact_at(&mut raw, 1024).context(IoSnafu {
        action: "read the writable disk's superblock",
        path,
    })?;
    Ext4Superblock::decode(&raw)
}

fn make_dir(path: &Path, meta: &Metadata, owned: bool) -> Result<()> {
    fs::create_dir(path).context(IoSnafu {
        action: "make the directory",
        path,
    })?;
    if owned {
        let current = fs::symlink_metadata(path).context(IoSnafu {
            action: "stat",
            path,
        })?;
        if current.uid() != meta.uid || current.gid() != meta.gid {
            std::os::unix::fs::chown(path, Some(meta.uid), Some(meta.gid)).context(IoSnafu {
                action: "set the owner of",
                path,
            })?;
        }
    }
    // After the owner: a change of owner may clear the set-ID bits.
    fs::set_permissions(path, fs::Permissions::from_mode(u32::from(meta.mode))).context(IoSnafu {
        action: "set the mode of",
        path,
    })
}

fn set_time(path: &Path, meta: &Metadata) -> Result<()> {
    let time = if meta.mtime >= 0 {
        SystemTime::UNIX_EPOCH + Duration::new(meta.mtime as u64, meta.mtime_nsec)
    } else {
        SystemTime::UNIX_EPOCH
    };
    let dir = fs::File::open(path).context(IoSnafu {
        action: "open the directory",
        path,
    })?;
    dir.set_times(fs::FileTimes::new().set_accessed(time).set_modified(time))
        .context(IoSnafu {
            action: "set the times of",
            path,
        })
}

#[cfg(test)]
#[path = "upper.test.rs"]
mod tests;

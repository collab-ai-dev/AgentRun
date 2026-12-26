//! A template version as its guest mounts it: one image under the guest's overlay, whose files may
//! have their data in others.

use std::io::Read;

use agentrun_layer_codec::ByteSource;

use crate::erofs::{ErofsImage, FT_DIR, Inode, InodeData};
use crate::error::{BuildError, Result, refuse};
use crate::tree::{S_IFCHR, S_IFMT};

/// The most bytes of one file a read takes at once.
const PIECE: usize = 1 << 20;

/// The images of a template version. A node number in the mounted one is what the guest's kernel
/// calls a file of the version by.
#[derive(Debug)]
pub struct MountedVersion<L> {
    image: ErofsImage<L>,
    devices: Vec<L>,
}

/// A name in a directory of the version.
pub(crate) struct Name {
    pub(crate) name: Vec<u8>,
    pub(crate) nid: u64,
    pub(crate) is_dir: bool,
}

impl<L: ByteSource> MountedVersion<L> {
    /// Opens `image`: the image of metadata over the version's layers, with `devices` the layers in
    /// the order of its device table (the base first), or the version's only layer, with none.
    pub fn open(image: L, devices: Vec<L>) -> Result<Self> {
        let image = ErofsImage::open(image)?;
        if devices.len() != usize::from(image.superblock().extra_devices) {
            return refuse(
                "a version's image",
                format!(
                    "{} layers, not the {} of its device table",
                    devices.len(),
                    image.superblock().extra_devices
                ),
            );
        }
        Ok(MountedVersion { image, devices })
    }

    pub(crate) fn root(&self) -> Result<Inode> {
        self.image.root()
    }

    pub(crate) fn inode(&self, nid: u64) -> Result<Inode> {
        self.image.inode(nid)
    }

    pub(crate) fn xattrs(&self, inode: &Inode) -> Result<Vec<(Vec<u8>, Vec<u8>)>> {
        self.image.xattrs(inode)
    }

    /// The target of the symbolic link `inode`, of at most `limit` bytes.
    pub(crate) fn target(&self, inode: &Inode, limit: u64) -> Result<Vec<u8>> {
        self.image.read_all(inode, limit)
    }

    /// What `dir` shows at `name`; none where it is no directory, or a whiteout stands there.
    pub(crate) fn find(&self, dir: &Inode, name: &[u8]) -> Result<Option<Inode>> {
        if !dir.is_dir() {
            return Ok(None);
        }
        let Some(entry) = self.image.find(dir, name)? else {
            return Ok(None);
        };
        let inode = self.image.inode(entry.nid)?;
        let is_whiteout = inode.mode & S_IFMT == S_IFCHR && inode.raw == 0;
        Ok((!is_whiteout).then_some(inode))
    }

    /// What the version shows at `path`, from its root; no link is followed.
    pub(crate) fn at(&self, path: &[u8]) -> Result<Option<Inode>> {
        let mut inode = self.root()?;
        for name in path.split(|&byte| byte == b'/') {
            if name.is_empty() {
                continue;
            }
            let Some(next) = self.find(&inode, name)? else {
                return Ok(None);
            };
            inode = next;
        }
        Ok(Some(inode))
    }

    /// The names in the directory `dir`.
    pub(crate) fn names(&self, dir: &Inode) -> Result<Vec<Name>> {
        let entries = self.image.read_dir(dir)?.into_iter();
        Ok(entries
            .filter(|entry| entry.name != b"." && entry.name != b"..")
            .map(|entry| Name {
                name: entry.name,
                nid: entry.nid,
                is_dir: entry.file_type == FT_DIR,
            })
            .collect())
    }

    /// The data of the regular file `inode`.
    pub(crate) fn file<'a>(&'a self, inode: &'a Inode) -> Result<VersionFile<'a, L>> {
        Ok(VersionFile {
            version: self,
            inode,
            data: self.image.data(inode)?,
            at: 0,
            error: None,
        })
    }
}

/// A file of the version read in pieces; an error is kept for the caller, the tar writer seeing an
/// I/O error.
pub(crate) struct VersionFile<'a, L> {
    version: &'a MountedVersion<L>,
    inode: &'a Inode,
    data: InodeData,
    at: u64,
    pub(crate) error: Option<BuildError>,
}

impl<L: ByteSource> Read for VersionFile<'_, L> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.inode.size.saturating_sub(self.at);
        let want = buf
            .len()
            .min(PIECE)
            .min(usize::try_from(left).unwrap_or(usize::MAX));
        if want == 0 {
            return Ok(0);
        }
        let MountedVersion { image, devices } = self.version;
        if let Err(error) =
            image.read_mapped(devices, self.inode, &self.data, self.at, &mut buf[..want])
        {
            self.error = Some(error);
            return Err(std::io::Error::other("the version cannot be read"));
        }
        self.at += want as u64;
        Ok(want)
    }
}

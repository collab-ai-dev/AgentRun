//! The export server's user-space EROFS reader: the plain layout a toolkit image has (4,096-byte
//! blocks, no compression, no extra devices), read with positioned reads of the image's
//! descriptor, so a guest's NFS calls never mount anything on the host.
//!
//! An inode is named by its node ID (the 32-byte slot it starts at in the metadata area), which
//! is what a file handle carries. Flat plain and flat inline data are read; a chunk-based or
//! compressed inode, a device table, the 48-bit layout and block sizes other than 4,096 refuse.
//! Every read is checked against the image's length, so a corrupt image answers an error and
//! never reads past itself.

use std::cmp::Ordering;
use std::io;
use std::os::fd::OwnedFd;

/// Where the superblock starts.
const SUPER_OFFSET: u64 = 1_024;
/// The superblock's magic.
const MAGIC: u32 = 0xE0F5_E1E2;
/// The one block size a toolkit image has.
pub const BLOCK_SIZE: u64 = 4_096;
/// It, as the size of a buffer.
const BLOCK_BYTES: usize = BLOCK_SIZE as usize;
/// An inode slot: a node ID counts them from the metadata area's start.
const SLOT_BYTES: u64 = 32;
/// A directory entry.
const DIRENT_BYTES: u64 = 12;
/// A block address that maps nothing.
const NULL_ADDR: u32 = u32::MAX;
/// The incompatible features a plain image may carry: zero padding alone. An image with files in
/// chunks or with a device table is refused as it is opened, and not at the first such file.
const ACCEPTED_INCOMPAT: u32 = 0x1;
/// The longest symbolic link.
pub const MAX_LINK_BYTES: u64 = 4_096;

/// Data layouts.
const LAYOUT_FLAT_PLAIN: u8 = 0;
const LAYOUT_FLAT_INLINE: u8 = 2;

/// File type bits of a mode.
pub const S_IFMT: u16 = 0o170_000;
/// A directory.
pub const S_IFDIR: u16 = 0o040_000;
/// A regular file.
pub const S_IFREG: u16 = 0o100_000;
/// A symbolic link.
pub const S_IFLNK: u16 = 0o120_000;
/// A character device.
pub const S_IFCHR: u16 = 0o020_000;
/// A block device.
pub const S_IFBLK: u16 = 0o060_000;
/// A FIFO.
pub const S_IFIFO: u16 = 0o010_000;
/// A socket.
pub const S_IFSOCK: u16 = 0o140_000;

/// Bytes an image is read from at offsets.
pub trait ImageBytes: Send + Sync {
    /// The bytes' length.
    fn len(&self) -> u64;

    /// Whether there are none.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Fills `buf` from `offset`; a read past the end is an error.
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()>;

    /// [`ImageBytes::read_exact_at`] that waits for no disk: [`io::ErrorKind::WouldBlock`] where
    /// the host does not hold every byte in memory, or cannot tell.
    fn read_held_at(&self, _offset: u64, _buf: &mut [u8]) -> io::Result<()> {
        Err(io::ErrorKind::WouldBlock.into())
    }
}

/// An image file, read with `pread`.
#[derive(Debug)]
pub struct FileBytes {
    file: OwnedFd,
    len: u64,
}

impl FileBytes {
    /// The image `file` of `len` bytes; its real length must be at least that.
    pub fn new(file: OwnedFd, len: u64) -> io::Result<Self> {
        let stat = rustix::fs::fstat(&file)?;
        let real = u64::try_from(stat.st_size).unwrap_or(0);
        if real < len {
            return Err(io::Error::other(format!(
                "the image holds {real} bytes, not {len}"
            )));
        }
        Ok(FileBytes { file, len })
    }
}

impl ImageBytes for FileBytes {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        check_range(self.len, offset, buf.len())?;
        let mut done = 0;
        while done < buf.len() {
            let read = rustix::io::pread(&self.file, &mut buf[done..], offset + done as u64)?;
            if read == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            done += read;
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    fn read_held_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        use rustix::io::{Errno, ReadWriteFlags, preadv2};
        check_range(self.len, offset, buf.len())?;
        let mut done = 0;
        while done < buf.len() {
            let mut left = [io::IoSliceMut::new(&mut buf[done..])];
            let at = offset + done as u64;
            match preadv2(&self.file, &mut left, at, ReadWriteFlags::NOWAIT) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(read) => done += read,
                // A filesystem without such reads: it may hold them, and does not say.
                Err(Errno::OPNOTSUPP) => return Err(io::ErrorKind::WouldBlock.into()),
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }
}

impl ImageBytes for Vec<u8> {
    fn len(&self) -> u64 {
        self.as_slice().len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        check_range(ImageBytes::len(self), offset, buf.len())?;
        let at = offset as usize;
        buf.copy_from_slice(&self[at..at + buf.len()]);
        Ok(())
    }

    fn read_held_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.read_exact_at(offset, buf)
    }
}

fn check_range(len: u64, offset: u64, count: usize) -> io::Result<()> {
    if offset.checked_add(count as u64).is_none_or(|end| end > len) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "a read past the image",
        ));
    }
    Ok(())
}

fn bad(reason: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason.into())
}

/// The byte `offset` past `start`: a file's length is what its inode says, so the sum may pass a
/// `u64`, and what saturates is past every image.
fn past(start: u64, offset: u64) -> u64 {
    start.saturating_add(offset)
}

fn le16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn le32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn le64(bytes: &[u8], at: usize) -> u64 {
    let mut word = [0u8; 8];
    word.copy_from_slice(&bytes[at..at + 8]);
    u64::from_le_bytes(word)
}

/// An inode as the image stores it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inode {
    /// Its node ID.
    pub nid: u64,
    /// Its mode, type bits included.
    pub mode: u16,
    /// Its link count.
    pub nlink: u32,
    /// Its size.
    pub size: u64,
    /// Its owner.
    pub uid: u32,
    /// Its group.
    pub gid: u32,
    /// Its modification time, seconds.
    pub mtime: i64,
    /// Its nanoseconds.
    pub mtime_nsec: u32,
    /// The device number of a device node.
    pub rdev: u32,
    layout: u8,
    raw: u32,
    /// Where its inline tail starts: after the inode and its attributes.
    body_end: u64,
}

impl Inode {
    /// The type bits.
    pub fn kind(&self) -> u16 {
        self.mode & S_IFMT
    }

    /// Whether it is a directory.
    pub fn is_dir(&self) -> bool {
        self.kind() == S_IFDIR
    }

    /// Whether it is a regular file.
    pub fn is_file(&self) -> bool {
        self.kind() == S_IFREG
    }

    /// Whether it is a symbolic link.
    pub fn is_symlink(&self) -> bool {
        self.kind() == S_IFLNK
    }

    /// The bytes it takes on the image, rounded to whole blocks.
    pub fn used(&self) -> u64 {
        self.size.div_ceil(BLOCK_SIZE) * BLOCK_SIZE
    }
}

/// One directory entry, at its position in the directory's data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirEntry<'a> {
    /// The name.
    pub name: &'a [u8],
    /// The node ID.
    pub nid: u64,
    /// Where the entry's record is in the directory's data: its block's start plus 12 bytes for
    /// each record before it in the block.
    pub position: u64,
    /// The position of the entry after it; the directory's size after the last.
    pub next: u64,
}

/// What the superblock says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Super {
    /// The root directory's node ID.
    pub root_nid: u64,
    /// The inodes.
    pub inodes: u64,
    /// The blocks.
    pub blocks: u64,
    /// The build time, seconds.
    pub build_time: u64,
    /// Its nanoseconds.
    pub build_time_nsec: u32,
    meta_blkaddr: u64,
}

/// An EROFS image of the plain layout.
#[derive(Debug)]
pub struct Erofs<S> {
    bytes: S,
    sb: Super,
}

impl<S> Erofs<S> {
    /// The same image, read through `view` of its bytes.
    pub fn through<'a, V>(&'a self, view: impl FnOnce(&'a S) -> V) -> Erofs<V> {
        Erofs {
            bytes: view(&self.bytes),
            sb: self.sb.clone(),
        }
    }
}

impl<S: ImageBytes> Erofs<S> {
    /// Opens an image: its magic, block size, features and length checked.
    pub fn open(bytes: S) -> io::Result<Self> {
        let mut raw = [0u8; 128];
        bytes.read_exact_at(SUPER_OFFSET, &mut raw)?;
        if le32(&raw, 0) != MAGIC {
            return Err(bad("no EROFS superblock"));
        }
        if 1u64 << raw[12].min(63) != BLOCK_SIZE {
            return Err(bad("a block size other than 4,096"));
        }
        let incompat = le32(&raw, 80);
        if incompat & !ACCEPTED_INCOMPAT != 0 {
            return Err(bad(format!(
                "incompatible features {incompat:#x} past the plain layout"
            )));
        }
        if le16(&raw, 86) != 0 {
            return Err(bad("extra devices"));
        }
        if raw[90] != 0 {
            return Err(bad("directory blocks larger than a block"));
        }
        let sb = Super {
            root_nid: u64::from(le16(&raw, 14)),
            inodes: le64(&raw, 16),
            build_time: le64(&raw, 24),
            build_time_nsec: le32(&raw, 32),
            blocks: u64::from(le32(&raw, 36)),
            meta_blkaddr: u64::from(le32(&raw, 40)),
        };
        if sb.blocks * BLOCK_SIZE > bytes.len() {
            return Err(bad("more blocks than the image holds"));
        }
        let image = Erofs { bytes, sb };
        if !image.inode(image.sb.root_nid)?.is_dir() {
            return Err(bad("a root that is not a directory"));
        }
        Ok(image)
    }

    /// The superblock.
    pub fn superblock(&self) -> &Super {
        &self.sb
    }

    /// The root directory's node ID.
    pub fn root_nid(&self) -> u64 {
        self.sb.root_nid
    }

    /// The inode `nid`.
    pub fn inode(&self, nid: u64) -> io::Result<Inode> {
        let offset = nid
            .checked_mul(SLOT_BYTES)
            .and_then(|at| at.checked_add(self.sb.meta_blkaddr * BLOCK_SIZE))
            .ok_or_else(|| bad("a node past the image"))?;
        // One read, whichever of its two sizes the inode has.
        let mut raw = [0u8; 64];
        let held = self.bytes.len().saturating_sub(offset).min(64) as usize;
        if held < 32 {
            return Err(bad("a node past the image"));
        }
        self.bytes.read_exact_at(offset, &mut raw[..held])?;
        let format = le16(&raw, 0);
        if format & !0x1f != 0 {
            return Err(bad(format!("an inode format {format:#x}")));
        }
        let extended = format & 1 != 0;
        let layout = ((format >> 1) & 0x7) as u8;
        let xattr_icount = le16(&raw, 2);
        let xattr_bytes = if xattr_icount == 0 {
            0
        } else {
            12 + 4 * (u64::from(xattr_icount) - 1)
        };
        let mode = le16(&raw, 4);
        let (inode_bytes, nlink, size, uid, gid, mtime, mtime_nsec) = if extended {
            if held < 64 {
                return Err(bad("a node past the image"));
            }
            (
                64,
                le32(&raw, 44),
                le64(&raw, 8),
                le32(&raw, 24),
                le32(&raw, 28),
                le64(&raw, 32) as i64,
                le32(&raw, 40),
            )
        } else {
            // On a directory the bit says that its `.` is left out.
            let nlink = if format & 0x10 != 0 && mode & S_IFMT != S_IFDIR {
                1
            } else {
                u32::from(le16(&raw, 6))
            };
            (
                32,
                nlink,
                u64::from(le32(&raw, 8)),
                u32::from(le16(&raw, 24)),
                u32::from(le16(&raw, 26)),
                (self.sb.build_time as i64).wrapping_add(i64::from(le32(&raw, 12))),
                self.sb.build_time_nsec,
            )
        };
        let raw_field = le32(&raw, 16);
        let kind = mode & S_IFMT;
        let device = kind == S_IFCHR || kind == S_IFBLK;
        if !device && !matches!(layout, LAYOUT_FLAT_PLAIN | LAYOUT_FLAT_INLINE) {
            return Err(bad(format!("node {nid} has data layout {layout}")));
        }
        Ok(Inode {
            nid,
            mode,
            nlink,
            size,
            uid,
            gid,
            mtime,
            mtime_nsec,
            rdev: if device { raw_field } else { 0 },
            layout,
            raw: raw_field,
            body_end: offset + inode_bytes + xattr_bytes,
        })
    }

    /// Reads up to `buf.len()` bytes of `inode`'s data at `offset`; answers how many, fewer at
    /// its end.
    pub fn read(&self, inode: &Inode, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        if offset >= inode.size || buf.is_empty() {
            return Ok(0);
        }
        let count = (inode.size - offset).min(buf.len() as u64) as usize;
        let buf = &mut buf[..count];
        let blkaddr = (inode.raw != NULL_ADDR).then_some(u64::from(inode.raw));
        match inode.layout {
            LAYOUT_FLAT_PLAIN => {
                let blkaddr = blkaddr.ok_or_else(|| bad("data with no block"))?;
                self.bytes
                    .read_exact_at(past(blkaddr * BLOCK_SIZE, offset), buf)?;
            }
            LAYOUT_FLAT_INLINE => {
                let full = inode.size.div_ceil(BLOCK_SIZE).saturating_sub(1) * BLOCK_SIZE;
                let tail = inode.size - full;
                if inode.body_end % BLOCK_SIZE + tail > BLOCK_SIZE {
                    return Err(bad("an inline tail crosses a block"));
                }
                let mut done = 0usize;
                if offset < full {
                    let n = (full - offset).min(count as u64) as usize;
                    let blkaddr = blkaddr.ok_or_else(|| bad("data with no block"))?;
                    self.bytes
                        .read_exact_at(past(blkaddr * BLOCK_SIZE, offset), &mut buf[..n])?;
                    done = n;
                }
                if done < count {
                    let at = offset + done as u64 - full;
                    self.bytes
                        .read_exact_at(inode.body_end + at, &mut buf[done..])?;
                }
            }
            _ => return Err(bad("a layout the server does not read")),
        }
        Ok(count)
    }

    fn read_whole(&self, inode: &Inode, limit: u64) -> io::Result<Vec<u8>> {
        if inode.size > limit {
            return Err(bad(format!("node {} past {limit} bytes", inode.nid)));
        }
        let mut out = vec![0u8; inode.size as usize];
        let read = self.read(inode, 0, &mut out)?;
        out.truncate(read);
        Ok(out)
    }

    /// The target of symbolic link `inode`.
    pub fn read_link(&self, inode: &Inode) -> io::Result<Vec<u8>> {
        if !inode.is_symlink() {
            return Err(bad("not a symbolic link"));
        }
        self.read_whole(inode, MAX_LINK_BYTES)
    }

    /// Hands the entries of directory `inode` at or after `position` to `take`, in their order,
    /// until it answers that it takes no more; answers whether the directory ended. It reads one
    /// block at a time, from that of `position`.
    pub fn list(
        &self,
        inode: &Inode,
        position: u64,
        mut take: impl FnMut(DirEntry<'_>) -> bool,
    ) -> io::Result<bool> {
        if !inode.is_dir() {
            return Err(bad("not a directory"));
        }
        let mut buffer = [0u8; BLOCK_BYTES];
        let mut first = (position % BLOCK_SIZE).div_ceil(DIRENT_BYTES) as usize;
        for index in position / BLOCK_SIZE..inode.size.div_ceil(BLOCK_SIZE) {
            let block = self.dir_block(inode, index, &mut buffer)?;
            for at in first..block.count {
                let (nid, name) = block.entry(at)?;
                let position = block.start + at as u64 * DIRENT_BYTES;
                let next = if at + 1 < block.count {
                    position + DIRENT_BYTES
                } else {
                    past(block.start, BLOCK_SIZE).min(inode.size)
                };
                let entry = DirEntry {
                    name,
                    nid,
                    position,
                    next,
                };
                if !take(entry) {
                    return Ok(false);
                }
            }
            first = 0;
        }
        Ok(true)
    }

    /// The entry `name` of directory `inode`. The names of a directory are sorted, as the format
    /// demands, and a block holds whole entries, so this halves the blocks and then the one
    /// block's entries: a directory of 65,536 names takes some ten reads of a block.
    pub fn lookup(&self, inode: &Inode, name: &[u8]) -> io::Result<Option<u64>> {
        if !inode.is_dir() {
            return Err(bad("not a directory"));
        }
        let mut buffer = [0u8; BLOCK_BYTES];
        let (mut low, mut high) = (0, inode.size.div_ceil(BLOCK_SIZE));
        while low < high {
            let middle = low + (high - low) / 2;
            let block = self.dir_block(inode, middle, &mut buffer)?;
            if name < block.entry(0)?.1 {
                high = middle;
            } else if name > block.entry(block.count - 1)?.1 {
                low = middle + 1;
            } else {
                return block.find(name);
            }
        }
        Ok(None)
    }

    fn dir_block<'b>(
        &self,
        inode: &Inode,
        index: u64,
        buffer: &'b mut [u8; BLOCK_BYTES],
    ) -> io::Result<DirBlock<'b>> {
        let start = index.saturating_mul(BLOCK_SIZE);
        let read = self.read(inode, start, buffer)?;
        DirBlock::of(&buffer[..read], start)
    }
}

/// One block of a directory: the records of its entries, and their names behind them.
struct DirBlock<'a> {
    bytes: &'a [u8],
    /// Its position in the directory's data.
    start: u64,
    /// Its entries, at least one.
    count: usize,
}

impl<'a> DirBlock<'a> {
    fn of(bytes: &'a [u8], start: u64) -> io::Result<Self> {
        if bytes.len() < DIRENT_BYTES as usize {
            return Err(bad("a directory block shorter than an entry"));
        }
        let first_name = usize::from(le16(bytes, 8));
        if first_name % DIRENT_BYTES as usize != 0 || first_name == 0 || first_name > bytes.len() {
            return Err(bad("a directory block's first name is misplaced"));
        }
        let block = DirBlock {
            bytes,
            start,
            count: first_name / DIRENT_BYTES as usize,
        };
        // A search among names that do not rise would miss one that is there, and a name with a
        // slash is none.
        let mut before: &[u8] = &[];
        for at in 0..block.count {
            let (_, name) = block.entry(at)?;
            if name <= before || name.iter().any(|byte| matches!(byte, 0 | b'/')) {
                return Err(bad("a directory block's names do not rise"));
            }
            before = name;
        }
        Ok(block)
    }

    /// The node ID and the name of entry `at`, which is less than `count`.
    fn entry(&self, at: usize) -> io::Result<(u64, &'a [u8])> {
        let record = at * DIRENT_BYTES as usize;
        let name_at = usize::from(le16(self.bytes, record + 8));
        let name_end = if at + 1 < self.count {
            usize::from(le16(self.bytes, record + DIRENT_BYTES as usize + 8))
        } else {
            // Zeros fill what the last name leaves of the block.
            let rest = self.bytes.get(name_at..).unwrap_or_default();
            name_at
                + rest
                    .iter()
                    .position(|byte| *byte == 0)
                    .unwrap_or(rest.len())
        };
        let names = self.count * DIRENT_BYTES as usize;
        if name_at < names || name_end < name_at || name_end > self.bytes.len() {
            return Err(bad("a directory entry's name is out of its block"));
        }
        if name_end == name_at || name_end - name_at > 255 {
            return Err(bad("a directory entry's name length"));
        }
        Ok((le64(self.bytes, record), &self.bytes[name_at..name_end]))
    }

    fn find(&self, name: &[u8]) -> io::Result<Option<u64>> {
        let (mut low, mut high) = (0, self.count);
        while low < high {
            let middle = low + (high - low) / 2;
            let (nid, found) = self.entry(middle)?;
            match name.cmp(found) {
                Ordering::Less => high = middle,
                Ordering::Greater => low = middle + 1,
                Ordering::Equal => return Ok(Some(nid)),
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
#[path = "erofs.test.rs"]
pub(crate) mod tests;

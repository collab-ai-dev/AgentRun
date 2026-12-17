//! The files subsystem's shared types and the Linux constants its calls read.

/// The bits of a mode that name a file's type.
pub const S_IFMT: u32 = 0o170_000;
pub const S_IFSOCK: u32 = 0o140_000;
pub const S_IFLNK: u32 = 0o120_000;
pub const S_IFREG: u32 = 0o100_000;
pub const S_IFBLK: u32 = 0o060_000;
pub const S_IFDIR: u32 = 0o040_000;
pub const S_IFCHR: u32 = 0o020_000;
pub const S_IFIFO: u32 = 0o010_000;

pub const O_ACCMODE: u32 = 0o3;
pub const O_RDONLY: u32 = 0o0;
pub const O_WRONLY: u32 = 0o1;
pub const O_RDWR: u32 = 0o2;
pub const O_CREAT: u32 = 0o100;
pub const O_EXCL: u32 = 0o200;
pub const O_NOCTTY: u32 = 0o400;
pub const O_TRUNC: u32 = 0o1000;
pub const O_APPEND: u32 = 0o2000;
pub const O_NONBLOCK: u32 = 0o4000;
pub const O_DSYNC: u32 = 0o10_000;
pub const O_ASYNC: u32 = 0o20_000;
pub const O_DIRECT: u32 = 0o40_000;
pub const O_LARGEFILE: u32 = 0o100_000;
pub const O_DIRECTORY: u32 = 0o200_000;
pub const O_NOFOLLOW: u32 = 0o400_000;
pub const O_NOATIME: u32 = 0o1_000_000;
pub const O_CLOEXEC: u32 = 0o2_000_000;
pub const O_PATH: u32 = 0o10_000_000;
/// The bit of `O_TMPFILE` beside `O_DIRECTORY`.
pub const O_TMPFILE_BIT: u32 = 0o20_000_000;
pub const O_TMPFILE: u32 = O_TMPFILE_BIT | O_DIRECTORY;
/// Every flag an open knows: the access mode and each flag from `O_CREAT` to the `O_TMPFILE` bit.
pub const VALID_OPEN_FLAGS: u32 = 0o37_777_703;

pub const AT_FDCWD: i32 = -100;
pub const AT_SYMLINK_NOFOLLOW: u32 = 0x100;
pub const AT_EACCESS: u32 = 0x200;
pub const AT_REMOVEDIR: u32 = 0x200;
pub const AT_SYMLINK_FOLLOW: u32 = 0x400;
pub const AT_NO_AUTOMOUNT: u32 = 0x800;
pub const AT_EMPTY_PATH: u32 = 0x1000;
pub const AT_STATX_FORCE_SYNC: u32 = 0x2000;
pub const AT_STATX_DONT_SYNC: u32 = 0x4000;
pub const AT_STATX_SYNC_TYPE: u32 = 0x6000;

pub const RESOLVE_NO_XDEV: u64 = 0x01;
pub const RESOLVE_NO_MAGICLINKS: u64 = 0x02;
pub const RESOLVE_NO_SYMLINKS: u64 = 0x04;
pub const RESOLVE_BENEATH: u64 = 0x08;
pub const RESOLVE_IN_ROOT: u64 = 0x10;
pub const RESOLVE_CACHED: u64 = 0x20;
/// The view scope: every open the sentry makes below a mount root or an anchor.
pub const VIEW_SCOPE: u64 =
    RESOLVE_BENEATH | RESOLVE_NO_XDEV | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_SYMLINKS;
/// A request with no descriptor whose path below its directory is relative and has no `..`.
pub const PROBE_SCOPE: u64 = RESOLVE_NO_XDEV | RESOLVE_NO_SYMLINKS;

pub const RENAME_NOREPLACE: u32 = 1;
pub const RENAME_EXCHANGE: u32 = 2;
pub const RENAME_WHITEOUT: u32 = 4;

pub const UTIME_NOW: i64 = (1 << 30) - 1;
pub const UTIME_OMIT: i64 = (1 << 30) - 2;

pub const F_OK: u32 = 0;
pub const X_OK: u32 = 1;
pub const W_OK: u32 = 2;
pub const R_OK: u32 = 4;

pub const CLOSE_RANGE_UNSHARE: u32 = 2;
pub const CLOSE_RANGE_CLOEXEC: u32 = 4;

/// The longest path a call reads, its NUL not counted.
pub const PATH_MAX: usize = 4095;
/// Links one resolution follows.
pub const MAX_LINKS: u32 = 40;

/// The `MS_` flags a view mount keeps.
pub const MNT_RDONLY: u32 = 1;
pub const MNT_NOSUID: u32 = 2;
pub const MNT_NODEV: u32 = 4;
pub const MNT_NOEXEC: u32 = 8;
pub const MNT_NOATIME: u32 = 1024;
pub const MNT_NODIRATIME: u32 = 2048;
pub const MNT_RELATIME: u32 = 1 << 21;
pub const MNT_STRICTATIME: u32 = 1 << 24;
/// Internal marks: own read-only, superblock read-only, unbindable.
pub const MNT_OWN_RDONLY: u32 = 1 << 28;
pub const MNT_SB_RDONLY: u32 = 1 << 29;
pub const MNT_UNBINDABLE: u32 = 1 << 30;

/// What a stat answers, as the guest kernel's `struct stat` holds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stat {
    /// The device as `st_dev` encodes it.
    pub dev: u64,
    pub ino: u64,
    pub nlink: u64,
    pub mode: u32,
    pub uid: u32,
    pub gid: u32,
    pub rdev: u64,
    pub size: i64,
    pub blksize: i64,
    pub blocks: i64,
    /// Seconds and nanoseconds.
    pub atime: (i64, i64),
    pub mtime: (i64, i64),
    pub ctime: (i64, i64),
}

impl Stat {
    /// The type bits.
    pub fn kind(&self) -> u32 {
        self.mode & S_IFMT
    }

    pub fn is_dir(&self) -> bool {
        self.kind() == S_IFDIR
    }

    pub fn is_link(&self) -> bool {
        self.kind() == S_IFLNK
    }

    pub fn is_reg(&self) -> bool {
        self.kind() == S_IFREG
    }

    /// The `struct stat` of x86-64, 144 bytes.
    pub fn to_bytes(&self) -> [u8; 144] {
        let mut b = [0u8; 144];
        put(&mut b, 0, self.dev);
        put(&mut b, 8, self.ino);
        put(&mut b, 16, self.nlink);
        b[24..28].copy_from_slice(&self.mode.to_ne_bytes());
        b[28..32].copy_from_slice(&self.uid.to_ne_bytes());
        b[32..36].copy_from_slice(&self.gid.to_ne_bytes());
        put(&mut b, 40, self.rdev);
        put(&mut b, 48, self.size as u64);
        put(&mut b, 56, self.blksize as u64);
        put(&mut b, 64, self.blocks as u64);
        put(&mut b, 72, self.atime.0 as u64);
        put(&mut b, 80, self.atime.1 as u64);
        put(&mut b, 88, self.mtime.0 as u64);
        put(&mut b, 96, self.mtime.1 as u64);
        put(&mut b, 104, self.ctime.0 as u64);
        put(&mut b, 112, self.ctime.1 as u64);
        b
    }

    /// The identity of the file: its type, device and inode.
    pub fn id(&self) -> FileId {
        FileId {
            kind: self.kind(),
            dev: self.dev,
            ino: self.ino,
        }
    }
}

/// The major number of an encoded device.
pub fn dev_major(dev: u64) -> u32 {
    (((dev >> 8) & 0xfff) | ((dev >> 32) & 0xffff_f000)) as u32
}

/// The minor number of an encoded device.
pub fn dev_minor(dev: u64) -> u32 {
    ((dev & 0xff) | ((dev >> 12) & 0xffff_ff00)) as u32
}

/// A device encoded as `st_dev` holds it.
pub fn make_dev(major: u32, minor: u32) -> u64 {
    let (major, minor) = (u64::from(major), u64::from(minor));
    (minor & 0xff) | ((major & 0xfff) << 8) | ((minor & !0xff) << 12) | ((major & !0xfff) << 32)
}

/// The minor number of a device [`make_dev`] packed.
pub fn minor_of(dev: u64) -> u32 {
    ((dev & 0xff) | ((dev >> 12) & !0xff)) as u32
}

/// The major number of a device [`make_dev`] packed.
pub fn major_of(dev: u64) -> u32 {
    (((dev >> 8) & 0xfff) | ((dev >> 32) & !0xfff)) as u32
}

fn put(b: &mut [u8], at: usize, v: u64) {
    b[at..at + 8].copy_from_slice(&v.to_ne_bytes());
}

/// The part of a stat that never changes for an open file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileId {
    /// The `S_IFMT` bits.
    pub kind: u32,
    pub dev: u64,
    pub ino: u64,
}

/// What `statfs` answers, as `struct statfs` of x86-64 holds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatFs {
    pub fs_type: i64,
    pub bsize: i64,
    pub blocks: u64,
    pub bfree: u64,
    pub bavail: u64,
    pub files: u64,
    pub ffree: u64,
    pub fsid: [i32; 2],
    pub namelen: i64,
    pub frsize: i64,
    pub flags: i64,
}

impl StatFs {
    /// The 120 bytes of `struct statfs`.
    pub fn to_bytes(&self) -> [u8; 120] {
        let mut b = [0u8; 120];
        put(&mut b, 0, self.fs_type as u64);
        put(&mut b, 8, self.bsize as u64);
        put(&mut b, 16, self.blocks);
        put(&mut b, 24, self.bfree);
        put(&mut b, 32, self.bavail);
        put(&mut b, 40, self.files);
        put(&mut b, 48, self.ffree);
        b[56..60].copy_from_slice(&self.fsid[0].to_ne_bytes());
        b[60..64].copy_from_slice(&self.fsid[1].to_ne_bytes());
        put(&mut b, 64, self.namelen as u64);
        put(&mut b, 72, self.frsize as u64);
        put(&mut b, 80, self.flags as u64);
        b
    }
}

/// One bind the launcher gave at the start, as the sentry's own guest mount holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LauncherBind {
    /// Its place in the first view.
    pub path: Vec<u8>,
    /// An `O_PATH` descriptor of the bind's root; for a bind of one file, of the file's directory.
    pub root: i32,
    /// For a bind of one file: the file's name in that directory.
    pub file: Option<Vec<u8>>,
    /// The `MS_` flags the view shows.
    pub flags: u32,
    pub fs_type: Vec<u8>,
    pub source: Vec<u8>,
}

#[cfg(test)]
#[path = "types.test.rs"]
mod tests;

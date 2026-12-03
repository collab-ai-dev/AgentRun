//! What the dump reads of a process: the files of its `/proc` directory and its memory, through
//! a [`Source`], and the parsers of their lines. [`ProcFs`] reads a real `/proc` (or a tree
//! shaped like one, for a test).

use std::io;
use std::path::PathBuf;

/// The files of `/proc` the dump reads, by their path below it (`"42/task/43/stat"`).
pub trait Source {
    /// A file's whole content.
    fn read(&self, path: &str) -> io::Result<Vec<u8>>;
    /// A link's target.
    fn read_link(&self, path: &str) -> io::Result<Vec<u8>>;
    /// The device and inode of the file a path names, following links.
    fn file_id(&self, path: &str) -> io::Result<(u64, u64)>;
    /// Bytes of a file at an offset (a process's `mem`); answers the count read.
    fn read_at(&self, path: &str, offset: u64, buf: &mut [u8]) -> io::Result<usize>;
    /// The numeric names of a directory (`""` for the processes, `"42/task"` for threads), in
    /// rising order.
    fn numbers(&self, path: &str) -> io::Result<Vec<i32>>;
}

/// A `/proc` tree on the file system.
#[derive(Clone, Debug)]
pub struct ProcFs {
    root: PathBuf,
}

impl ProcFs {
    pub fn new(root: impl Into<PathBuf>) -> ProcFs {
        ProcFs { root: root.into() }
    }

    fn path(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }
}

impl Source for ProcFs {
    fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        std::fs::read(self.path(path))
    }

    fn read_link(&self, path: &str) -> io::Result<Vec<u8>> {
        let target = std::fs::read_link(self.path(path))?;
        Ok(target.into_os_string().into_encoded_bytes())
    }

    #[cfg(unix)]
    fn file_id(&self, path: &str) -> io::Result<(u64, u64)> {
        use std::os::unix::fs::MetadataExt;
        let m = std::fs::metadata(self.path(path))?;
        Ok((m.dev(), m.ino()))
    }

    #[cfg(not(unix))]
    fn file_id(&self, _path: &str) -> io::Result<(u64, u64)> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }

    #[cfg(unix)]
    fn read_at(&self, path: &str, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        use std::os::unix::fs::FileExt;
        std::fs::File::open(self.path(path))?.read_at(buf, offset)
    }

    #[cfg(not(unix))]
    fn read_at(&self, _path: &str, _offset: u64, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }

    fn numbers(&self, path: &str) -> io::Result<Vec<i32>> {
        let mut out: Vec<i32> = std::fs::read_dir(self.path(path))?
            .filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok())
            .collect();
        out.sort_unstable();
        Ok(out)
    }
}

/// One line of `maps`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mapping {
    pub start: u64,
    pub end: u64,
    pub exec: bool,
    pub offset: u64,
    pub path: String,
}

/// Parses `maps`; a line that does not parse is passed over.
pub fn parse_maps(text: &str) -> Vec<Mapping> {
    text.lines()
        .filter_map(|line| {
            let mut w = line.splitn(6, ' ');
            let (a, b) = w.next()?.split_once('-')?;
            let perms = w.next()?;
            let offset = u64::from_str_radix(w.next()?, 16).ok()?;
            let _device = w.next()?;
            let _inode = w.next()?;
            let path = w.next().unwrap_or("").trim_start().to_owned();
            Some(Mapping {
                start: u64::from_str_radix(a, 16).ok()?,
                end: u64::from_str_radix(b, 16).ok()?,
                exec: perms.as_bytes().get(2) == Some(&b'x'),
                offset,
                path,
            })
        })
        .collect()
}

/// The fields of `stat` the dump reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stat {
    pub comm: String,
    pub state: String,
    pub ppid: i32,
    /// User and system time, in clock ticks.
    pub ticks: u64,
}

/// Parses `stat`: the name between the first `(` and the last `)` (it may hold both and spaces),
/// then the fields past it.
pub fn parse_stat(text: &str) -> Option<Stat> {
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    let comm = text.get(open + 1..close)?.to_owned();
    let rest: Vec<&str> = text.get(close + 1..)?.split_whitespace().collect();
    // Past the name: state (3), ppid (4), ..., utime (14), stime (15).
    let utime: u64 = rest.get(11)?.parse().ok()?;
    let stime: u64 = rest.get(12)?.parse().ok()?;
    Some(Stat {
        comm,
        state: (*rest.first()?).to_owned(),
        ppid: rest.get(1)?.parse().ok()?,
        ticks: utime.saturating_add(stime),
    })
}

/// The innermost ID of the `NSpid` line of `status`.
pub fn innermost_nspid(status: &str) -> Option<i32> {
    status
        .lines()
        .find_map(|l| l.strip_prefix("NSpid:"))?
        .split_whitespace()
        .last()?
        .parse()
        .ok()
}

/// A thread's host call, from its `syscall` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostCall {
    /// The thread runs.
    Running,
    /// The thread is in a call (`nr` -1 where it is blocked outside one), with its arguments,
    /// stack pointer and instruction pointer.
    In {
        nr: i64,
        args: Vec<u64>,
        sp: u64,
        pc: u64,
    },
}

fn hex(word: &str) -> Option<u64> {
    u64::from_str_radix(word.strip_prefix("0x").unwrap_or(word), 16).ok()
}

/// Parses `syscall`: `running`, or the number, its arguments, the stack pointer and the
/// instruction pointer.
pub fn parse_syscall(text: &str) -> Option<HostCall> {
    let text = text.trim();
    if text == "running" {
        return Some(HostCall::Running);
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let nr: i64 = words.first()?.parse().ok()?;
    if words.len() < 3 {
        return None;
    }
    let pc = hex(words[words.len() - 1])?;
    let sp = hex(words[words.len() - 2])?;
    let args = words[1..words.len() - 2]
        .iter()
        .map(|w| hex(w))
        .collect::<Option<Vec<u64>>>()?;
    Some(HostCall::In { nr, args, sp, pc })
}

/// The lines of a kernel `stack` file without their `[<...>] ` prefix, at most `max`.
pub fn kernel_lines(text: &str, max: usize) -> Vec<String> {
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let l = l.trim_start();
            match l.strip_prefix("[<").and_then(|r| r.split_once(">] ")) {
                Some((_, rest)) => rest.to_owned(),
                None => l.to_owned(),
            }
        })
        .take(max)
        .collect()
}

#[cfg(test)]
#[path = "proc.test.rs"]
mod tests;

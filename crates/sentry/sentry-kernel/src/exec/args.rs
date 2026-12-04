//! An exec's strings: the path, the arguments and the environment read from the application a
//! page at a time, within their budget; and the `#!` line of a script.

use crate::context::ThreadContext;
use crate::mm::record::PAGE;
use crate::platform::{Errno, SysResult};

/// The most bytes of a path, its NUL aside.
pub const PATH_MAX: usize = 4095;
/// The most bytes of one argument or environment string, its NUL included.
pub const STRING_MAX: usize = 131_072;
/// The least and the most of the argument budget.
pub const BUDGET_MIN: u64 = 128 << 10;
pub const BUDGET_MAX: u64 = 2 << 20;
/// Pages the reader keeps.
pub const CACHED_PAGES: usize = 16;
/// The bytes of a script's first line the exec reads.
pub const SCRIPT_HEAD: usize = 256;
/// Levels of scripts at most.
pub const SCRIPT_LEVELS: usize = 5;

/// The argument budget of a stack limit: a quarter, clamped to 128 KiB and 2 MiB.
pub fn budget(stack_limit: u64) -> u64 {
    (stack_limit / 4).clamp(BUDGET_MIN, BUDGET_MAX)
}

/// A reader of application memory a page at a time, which keeps the last 16 pages.
pub struct UserReader<'a> {
    ctx: &'a ThreadContext,
    pages: Vec<(u64, Box<[u8]>)>,
}

impl std::fmt::Debug for UserReader<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UserReader")
            .field("pages", &self.pages.len())
            .finish()
    }
}

impl<'a> UserReader<'a> {
    pub fn new(ctx: &'a ThreadContext) -> UserReader<'a> {
        UserReader {
            ctx,
            pages: Vec::with_capacity(CACHED_PAGES),
        }
    }

    fn page(&mut self, at: u64) -> SysResult<&[u8]> {
        let base = at & !(PAGE - 1);
        if let Some(i) = self.pages.iter().position(|(b, _)| *b == base) {
            return Ok(&self.pages[i].1);
        }
        let mut buf = vec![0u8; PAGE as usize].into_boxed_slice();
        self.ctx
            .space
            .read(base, &mut buf)
            .map_err(|_| Errno::EFAULT)?;
        if self.pages.len() >= CACHED_PAGES {
            self.pages.remove(0);
        }
        self.pages.push((base, buf));
        Ok(&self.pages[self.pages.len() - 1].1)
    }

    /// A string at `addr` of at most `max` bytes with its NUL; a longer one answers `too_long`.
    pub fn string(&mut self, addr: u64, max: usize, too_long: Errno) -> SysResult<Vec<u8>> {
        let mut out = Vec::new();
        let mut at = addr;
        loop {
            let off = (at & (PAGE - 1)) as usize;
            let page = self.page(at)?;
            let rest = &page[off..];
            match rest.iter().position(|&b| b == 0) {
                Some(n) => {
                    if out.len() + n + 1 > max {
                        return Err(too_long);
                    }
                    out.extend_from_slice(&rest[..n]);
                    return Ok(out);
                }
                None => {
                    if out.len() + rest.len() >= max {
                        return Err(too_long);
                    }
                    out.extend_from_slice(rest);
                    at = at.checked_add(rest.len() as u64).ok_or(Errno::EFAULT)?;
                }
            }
        }
    }

    /// The 8-byte word at `addr`.
    pub fn word(&mut self, addr: u64) -> SysResult<u64> {
        let mut w = [0u8; 8];
        for (i, b) in w.iter_mut().enumerate() {
            let at = addr.checked_add(i as u64).ok_or(Errno::EFAULT)?;
            let off = (at & (PAGE - 1)) as usize;
            *b = self.page(at)?[off];
        }
        Ok(u64::from_le_bytes(w))
    }

    /// The strings of the null-terminated vector at `addr` (null: none), each costing its
    /// length plus 9 bytes of `budget`.
    pub fn vector(&mut self, addr: u64, budget: &mut u64) -> SysResult<Vec<Vec<u8>>> {
        let mut out = Vec::new();
        if addr == 0 {
            return Ok(out);
        }
        let mut at = addr;
        loop {
            let p = self.word(at)?;
            if p == 0 {
                return Ok(out);
            }
            let s = self.string(p, STRING_MAX, Errno::E2BIG)?;
            let cost = s.len() as u64 + 9;
            if cost > *budget {
                return Err(Errno::E2BIG);
            }
            *budget -= cost;
            out.push(s);
            at = at.checked_add(8).ok_or(Errno::EFAULT)?;
        }
    }
}

/// A script's `#!` line: the interpreter and its one argument.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shebang {
    pub interp: Vec<u8>,
    pub arg: Option<Vec<u8>>,
}

fn space_or_tab(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

/// Parses the first bytes of a file: `None` when it is no script, `ENOEXEC` for a bad line.
/// The line ends at the first newline; with none, the interpreter's name must end inside the
/// bytes. A carriage return is part of the name; trailing spaces and tabs are trimmed; the
/// argument is the rest of the line.
pub fn shebang(head: &[u8]) -> SysResult<Option<Shebang>> {
    let Some(rest) = head.strip_prefix(b"#!") else {
        return Ok(None);
    };
    let (line, ended) = match rest.iter().position(|&b| b == b'\n') {
        Some(n) => (&rest[..n], true),
        None => (rest, false),
    };
    let start = line
        .iter()
        .position(|&b| !space_or_tab(b))
        .ok_or(Errno::ENOEXEC)?;
    let line = &line[start..];
    let name_end = line
        .iter()
        .position(|&b| space_or_tab(b) || (!ended && b == 0));
    // A file shorter than the kernel's 256-byte buffer reads as padded with NULs, which end a
    // name the file itself does not end.
    let short = head.len() < 256;
    let (name, after) = match name_end {
        Some(n) => (&line[..n], &line[n..]),
        None if ended || short => (line, &line[line.len()..]),
        None => return Err(Errno::ENOEXEC),
    };
    let name = match name.iter().position(|&b| b == 0) {
        Some(n) => &name[..n],
        None => name,
    };
    if name.is_empty() {
        return Err(Errno::ENOEXEC);
    }
    let after = match after.iter().position(|&b| b == 0) {
        Some(n) if !ended => &after[..n],
        _ => after,
    };
    let arg_start = after.iter().position(|&b| !space_or_tab(b));
    let arg = arg_start.map(|s| {
        let a = &after[s..];
        let end = a
            .iter()
            .rposition(|&b| !space_or_tab(b))
            .map_or(0, |e| e + 1);
        a[..end].to_vec()
    });
    Ok(Some(Shebang {
        interp: name.to_vec(),
        arg: arg.filter(|a| !a.is_empty()),
    }))
}

#[cfg(test)]
#[path = "args.test.rs"]
mod tests;

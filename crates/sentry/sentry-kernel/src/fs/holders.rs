//! The holders of a path: the processes that hold a view path or a file below it, which the
//! control channel's `Holders` lists before a launcher takes back what it bound.
//!
//! A process holds a path through an open file of any of its descriptor tables, the working
//! directory or the root of any of its filesystem contexts, a mapping of a file, or its
//! executable. Paths compare by their names: a path holds itself and every path below it.

use std::sync::Arc;

use super::view::below;
use super::{FdTable, FsContext};
use crate::kernel::Kernel;
use crate::mm::record::Backing;
use crate::task::Process;

/// Whether `held` is `path` or lies below it.
fn at_or_below(path: &[u8], held: &[u8]) -> bool {
    below(path, held).is_some()
}

/// The descriptor tables of the threads of `process`, each once.
pub fn fd_tables(process: &Process) -> Vec<Arc<FdTable>> {
    let threads = process.state.lock().threads.clone();
    let mut tables: Vec<Arc<FdTable>> = Vec::new();
    for t in &threads {
        let table = t.fs.files.get();
        if !tables.iter().any(|x| Arc::ptr_eq(x, &table)) {
            tables.push(table);
        }
    }
    tables
}

/// Whether `process` holds `path` (absolute and normal) or a file below it.
pub fn holds(process: &Process, path: &[u8]) -> bool {
    let (threads, exe) = {
        let s = process.state.lock();
        (s.threads.clone(), s.exec.exe.clone())
    };
    if !exe.is_empty() && at_or_below(path, &exe) {
        return true;
    }
    let mut contexts: Vec<Arc<FsContext>> = Vec::new();
    for t in &threads {
        let context = t.fs.context.get();
        if !contexts.iter().any(|x| Arc::ptr_eq(x, &context)) {
            contexts.push(context);
        }
    }
    drop(threads);
    for c in &contexts {
        let state = c.state();
        if at_or_below(path, &state.cwd)
            || state.root.as_deref().is_some_and(|r| at_or_below(path, r))
        {
            return true;
        }
    }
    for table in fd_tables(process) {
        for n in table.numbers() {
            let held = table
                .get(n)
                .is_some_and(|f| f.path.as_deref().is_some_and(|p| at_or_below(path, p)));
            if held {
                return true;
            }
        }
    }
    let map = process.mm.map.get();
    map.lock().iter().any(|m| match &m.backing {
        Backing::File(f) => at_or_below(path, &f.path),
        _ => false,
    })
}

/// A path made absolute and normal by its names alone: from `/`, `.` and empty names dropped,
/// `..` taking the name before it away.
fn normal(path: &[u8]) -> Vec<u8> {
    let mut names: Vec<&[u8]> = Vec::new();
    for n in super::path::names(path) {
        match n {
            b"." => {}
            b".." => {
                names.pop();
            }
            n => names.push(n),
        }
    }
    let mut out = Vec::with_capacity(path.len() + 1);
    for n in names {
        out.push(b'/');
        out.extend_from_slice(n);
    }
    if out.is_empty() {
        out.push(b'/');
    }
    out
}

/// The live processes (neither zombie nor reaped) that hold `path` or a file below it, by ID,
/// at most `limit` of them. A relative path is taken from `/`.
pub fn holders(kernel: &Kernel, path: &[u8], limit: usize) -> Vec<Arc<Process>> {
    let path = normal(path);
    let mut all: Vec<Arc<Process>> = kernel.table.lock().processes().cloned().collect();
    all.sort_by_key(|p| p.id());
    all.into_iter()
        .filter(|p| p.state.lock().zombie.is_none())
        .filter(|p| holds(p, &path))
        .take(limit)
        .collect()
}

#[cfg(test)]
#[path = "holders.test.rs"]
mod tests;

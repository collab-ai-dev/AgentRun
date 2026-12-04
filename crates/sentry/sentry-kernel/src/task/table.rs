//! The table: processes and threads in two maps, and the ID counters. Process and thread IDs share
//! one space; a spawn uses its process ID as its first thread's ID.

use std::collections::HashSet;
use std::sync::Arc;

use super::process::Process;
use super::thread::Thread;
use crate::map::{FastMap, fast_map};

/// Tasks (threads, process-only IDs, ended traced threads a trace keeps) at most.
pub const TASK_LIMIT: usize = 65_536;
/// The first ID the table gives.
pub const FIRST_ID: i32 = 2;
/// At this the next ID becomes [`FIRST_ID`] again.
pub const ID_WRAP: i32 = 4_000_000;

/// The table of every task.
#[derive(Debug)]
pub struct Table {
    next: i32,
    wrapped: bool,
    last: i32,
    processes: FastMap<i32, Arc<Process>>,
    threads: FastMap<i32, Arc<Thread>>,
    /// IDs a process holds and no thread: a zombie, or a process whose first thread ended before
    /// the others.
    process_only: usize,
    /// Ended traced threads a trace keeps for its tracer.
    kept_traced: usize,
}

impl Default for Table {
    fn default() -> Table {
        Table::new()
    }
}

impl Table {
    pub fn new() -> Table {
        Table {
            next: FIRST_ID,
            wrapped: false,
            last: 0,
            processes: fast_map(),
            threads: fast_map(),
            process_only: 0,
            kept_traced: 0,
        }
    }

    /// The IDs in use: the threads, the process-only IDs and the kept traced threads.
    pub fn in_use(&self) -> usize {
        self.threads.len() + self.process_only + self.kept_traced
    }

    /// The last ID given, alive or not.
    pub fn last_id(&self) -> i32 {
        self.last
    }

    /// Whether the ID counter has wrapped.
    pub fn wrapped(&self) -> bool {
        self.wrapped
    }

    /// A new ID, or `None` at the task bound or when one round of tries found none free. Once
    /// wrapped, an ID a live process uses as its group or its session is skipped too: before the
    /// wrap no such ID can come again.
    pub fn new_id(&mut self) -> Option<i32> {
        if self.in_use() >= TASK_LIMIT {
            return None;
        }
        let groups = if self.wrapped {
            self.groups_and_sessions()
        } else {
            HashSet::new()
        };
        let tries = (ID_WRAP - FIRST_ID) as usize;
        for _ in 0..tries {
            let id = self.next;
            self.next += 1;
            if self.next >= ID_WRAP {
                self.next = FIRST_ID;
                self.wrapped = true;
            }
            if self.processes.contains_key(&id) || self.threads.contains_key(&id) {
                continue;
            }
            if groups.contains(&id) {
                continue;
            }
            self.last = id;
            return Some(id);
        }
        None
    }

    /// Every process group and session a live process uses. The table's lock comes before a
    /// process state's.
    fn groups_and_sessions(&self) -> HashSet<i32> {
        let mut ids = HashSet::new();
        for p in self.processes.values() {
            let (pgid, sid) = {
                let s = p.state.lock();
                (s.pgid, s.sid)
            };
            ids.insert(pgid);
            ids.insert(sid);
        }
        ids
    }

    /// Gives back an ID a failed clone took, so the next ID is that one again.
    pub fn give_back(&mut self, id: i32) {
        let following = if id + 1 >= ID_WRAP { FIRST_ID } else { id + 1 };
        if self.next == following
            && !self.processes.contains_key(&id)
            && !self.threads.contains_key(&id)
        {
            self.next = id;
        }
    }

    /// Enters a process.
    pub fn insert_process(&mut self, process: Arc<Process>) {
        let id = process.id();
        if self.processes.insert(id, process).is_none() && !self.threads.contains_key(&id) {
            self.process_only += 1;
        }
    }

    /// Takes a process out.
    pub fn remove_process(&mut self, id: i32) -> Option<Arc<Process>> {
        let p = self.processes.remove(&id)?;
        if !self.threads.contains_key(&id) {
            self.process_only -= 1;
        }
        Some(p)
    }

    /// Enters a thread.
    pub fn insert_thread(&mut self, thread: Arc<Thread>) {
        let id = thread.id();
        if self.threads.insert(id, thread).is_none() && self.processes.contains_key(&id) {
            self.process_only -= 1;
        }
    }

    /// Takes a thread out.
    pub fn remove_thread(&mut self, id: i32) -> Option<Arc<Thread>> {
        let t = self.threads.remove(&id)?;
        if self.processes.contains_key(&id) {
            self.process_only += 1;
        }
        Some(t)
    }

    /// Counts an ended traced thread a trace keeps for its tracer.
    pub fn keep_traced(&mut self) {
        self.kept_traced += 1;
    }

    /// Releases one.
    pub fn release_traced(&mut self) {
        self.kept_traced = self.kept_traced.saturating_sub(1);
    }

    pub fn process(&self, id: i32) -> Option<&Arc<Process>> {
        self.processes.get(&id)
    }

    pub fn thread(&self, id: i32) -> Option<&Arc<Thread>> {
        self.threads.get(&id)
    }

    pub fn processes(&self) -> impl Iterator<Item = &Arc<Process>> {
        self.processes.values()
    }

    pub fn threads(&self) -> impl Iterator<Item = &Arc<Thread>> {
        self.threads.values()
    }

    pub fn process_count(&self) -> usize {
        self.processes.len()
    }

    pub fn thread_count(&self) -> usize {
        self.threads.len()
    }

    /// IDs a process holds and no thread.
    pub fn process_only(&self) -> usize {
        self.process_only
    }

    /// Sets the next ID: a test reaches the wrap without four million spawns.
    #[cfg(test)]
    pub(crate) fn set_next(&mut self, next: i32, wrapped: bool) {
        self.next = next;
        self.wrapped = wrapped;
    }
}

#[cfg(test)]
#[path = "table.test.rs"]
mod tests;

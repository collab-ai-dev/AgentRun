//! Executions and sessions belong to the sandbox, not to the connection that started them. The
//! table holds every process's record by kind and ID, the names of running executions, and the
//! exited processes in the order they exited: an exited process keeps its record until 64 later
//! exits push it out. A process that has not exited is never evicted.

use std::collections::VecDeque;
use std::sync::Arc;

use ahash::AHashMap;

use crate::bounds::AgentBounds;

/// Which ID space a process ID belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProcessKind {
    /// An execution: `Execute`.
    Execution,
    /// A session: `CreateSession`.
    Session,
}

/// A process by kind and ID; IDs start at 1 in each kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProcessRef {
    /// The kind.
    pub kind: ProcessKind,
    /// The ID, at least 1.
    pub id: u64,
}

/// Why a start was refused before anything started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// An execution of that name runs: the start answers it, `started: false`.
    NameRunning(ProcessRef),
    /// The live processes are at their bound.
    Exhausted,
}

/// Every process record of the sandbox. `P` is the caller's record.
pub struct ProcessTable<P> {
    live_bound: usize,
    exited_kept: usize,
    next_execution: u64,
    next_session: u64,
    records: AHashMap<ProcessRef, Arc<P>>,
    names: AHashMap<String, ProcessRef>,
    running: usize,
    exited: VecDeque<ProcessRef>,
}

impl<P> std::fmt::Debug for ProcessTable<P> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProcessTable")
            .field("records", &self.records.len())
            .field("running", &self.running)
            .field("exited", &self.exited.len())
            .field("names", &self.names.len())
            .finish()
    }
}

impl<P> ProcessTable<P> {
    /// An empty table under `bounds`.
    pub fn new(bounds: &AgentBounds) -> ProcessTable<P> {
        ProcessTable {
            live_bound: bounds.live_processes,
            exited_kept: bounds.exited_kept,
            next_execution: 1,
            next_session: 1,
            records: AHashMap::new(),
            names: AHashMap::new(),
            running: 0,
            exited: VecDeque::new(),
        }
    }

    /// Processes reserved or running.
    pub fn running(&self) -> usize {
        self.running
    }

    /// Reserves an ID (and the name, for a named execution) for a process about to start.
    /// Insert its record with [`ProcessTable::insert`], or give the reservation back with
    /// [`ProcessTable::abandon`] if nothing started.
    pub fn reserve(
        &mut self,
        kind: ProcessKind,
        name: Option<&str>,
    ) -> Result<ProcessRef, Refusal> {
        if let Some(name) = name
            && let Some(running) = self.names.get(name)
        {
            return Err(Refusal::NameRunning(*running));
        }
        if self.running >= self.live_bound {
            return Err(Refusal::Exhausted);
        }
        let next = match kind {
            ProcessKind::Execution => &mut self.next_execution,
            ProcessKind::Session => &mut self.next_session,
        };
        let process = ProcessRef { kind, id: *next };
        *next += 1;
        self.running += 1;
        if let Some(name) = name {
            self.names.insert(name.to_string(), process);
        }
        Ok(process)
    }

    /// The record of a reserved process that started.
    pub fn insert(&mut self, process: ProcessRef, record: Arc<P>) {
        self.records.insert(process, record);
    }

    /// Gives a reservation back: nothing started.
    pub fn abandon(&mut self, process: ProcessRef, name: Option<&str>) {
        self.running = self.running.saturating_sub(1);
        self.release_name(process, name);
        self.records.remove(&process);
    }

    /// The record of a process, running or exited.
    pub fn get(&self, process: ProcessRef) -> Option<Arc<P>> {
        self.records.get(&process).cloned()
    }

    /// The running execution of a name.
    pub fn named(&self, name: &str) -> Option<ProcessRef> {
        self.names.get(name).copied()
    }

    /// A process exited: its name is free, and it joins the exited in exit order. Answers the
    /// records the exit pushed out, oldest first.
    pub fn exited(&mut self, process: ProcessRef, name: Option<&str>) -> Vec<Arc<P>> {
        self.running = self.running.saturating_sub(1);
        self.release_name(process, name);
        self.exited.push_back(process);
        let mut evicted = Vec::new();
        while self.exited.len() > self.exited_kept {
            if let Some(old) = self.exited.pop_front()
                && let Some(record) = self.records.remove(&old)
            {
                evicted.push(record);
            }
        }
        evicted
    }

    /// The exited processes' records, the first to exit first.
    pub fn exited_records(&self) -> impl Iterator<Item = &Arc<P>> {
        self.exited
            .iter()
            .filter_map(|process| self.records.get(process))
    }

    /// Every record, running or exited.
    pub fn records(&self) -> impl Iterator<Item = (&ProcessRef, &Arc<P>)> {
        self.records.iter()
    }

    fn release_name(&mut self, process: ProcessRef, name: Option<&str>) {
        if let Some(name) = name
            && self.names.get(name) == Some(&process)
        {
            self.names.remove(name);
        }
    }
}

#[cfg(test)]
#[path = "processes.test.rs"]
mod tests;

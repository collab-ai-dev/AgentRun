//! PID namespaces. The first namespace's IDs are the table's own; a namespace a process made
//! gives each of its processes an ID of its own, from 1, in it and in every ancestor below the
//! first.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::lock::Lock;
use crate::map::{FastMap, fast_map};
use crate::platform::{Errno, SysResult};

/// Levels of namespaces below the first, at most.
pub const MAX_DEPTH: u32 = 32;
/// Namespaces that processes made, live at once, at most.
pub const MAX_LIVE: usize = 1024;
/// The highest ID of a namespace; past it IDs restart at [`RESTART_ID`].
pub const TOP_ID: i32 = 3_999_999;
/// Where IDs restart past the top.
pub const RESTART_ID: i32 = 300;

#[derive(Debug)]
struct NsState {
    next: i32,
    by_local: FastMap<i32, i32>,
    by_global: FastMap<i32, i32>,
    init_ended: bool,
}

/// One PID namespace.
pub struct PidNamespace {
    number: super::nsnum::NsNumber,
    level: u32,
    parent: Option<Arc<PidNamespace>>,
    state: Lock<NsState>,
    live: Option<Arc<AtomicUsize>>,
    owner: std::sync::OnceLock<super::userns::NsRef>,
}

impl PidNamespace {
    /// The user namespace that owns it (unset: the first).
    pub fn owner(&self) -> super::userns::NsRef {
        self.owner.get().cloned().unwrap_or(None)
    }

    /// Records the owner of a namespace a process made, once.
    pub fn set_owner(&self, owner: super::userns::NsRef) {
        let _ = self.owner.set(owner);
    }

    /// The first namespace: its IDs are the table's.
    pub fn first() -> Arc<PidNamespace> {
        Arc::new(PidNamespace {
            number: Default::default(),
            level: 0,
            parent: None,
            state: Lock::new(NsState {
                next: 1,
                by_local: fast_map(),
                by_global: fast_map(),
                init_ended: false,
            }),
            live: None,
            owner: std::sync::OnceLock::new(),
        })
    }

    /// A new child of `parent`: `ENOSPC` past [`MAX_DEPTH`] levels or [`MAX_LIVE`] live made
    /// namespaces, counted in `live`.
    pub fn child(
        parent: &Arc<PidNamespace>,
        live: &Arc<AtomicUsize>,
    ) -> SysResult<Arc<PidNamespace>> {
        if parent.level >= MAX_DEPTH {
            return Err(Errno::ENOSPC);
        }
        if live
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < MAX_LIVE).then_some(n + 1)
            })
            .is_err()
        {
            return Err(Errno::ENOSPC);
        }
        Ok(Arc::new(PidNamespace {
            number: Default::default(),
            level: parent.level + 1,
            parent: Some(Arc::clone(parent)),
            state: Lock::new(NsState {
                next: 1,
                by_local: fast_map(),
                by_global: fast_map(),
                init_ended: false,
            }),
            live: Some(Arc::clone(live)),
            owner: std::sync::OnceLock::new(),
        }))
    }

    /// The number `/proc/<pid>/ns/pid` shows of a namespace a process made.
    pub fn number(&self) -> u32 {
        self.number.get()
    }

    /// The level below the first (0 for the first).
    pub fn level(&self) -> u32 {
        self.level
    }

    pub fn parent(&self) -> Option<&Arc<PidNamespace>> {
        self.parent.as_ref()
    }

    pub fn is_first(&self) -> bool {
        self.parent.is_none()
    }

    /// Enters the process of table ID `global` in this namespace and each ancestor below the
    /// first. A namespace whose process 1 ended takes no new process (`ENOMEM`); one with no free
    /// ID answers `EAGAIN`. A failure leaves no ID taken.
    pub fn attach(&self, global: i32) -> SysResult<()> {
        let mut done: Vec<&PidNamespace> = Vec::new();
        let mut ns = Some(self);
        while let Some(n) = ns {
            if n.is_first() {
                break;
            }
            if let Err(e) = n.attach_here(global) {
                for d in done {
                    d.detach_here(global, true);
                }
                return Err(e);
            }
            done.push(n);
            ns = n.parent.as_deref();
        }
        Ok(())
    }

    fn attach_here(&self, global: i32) -> SysResult<i32> {
        let mut s = self.state.lock();
        if s.init_ended {
            return Err(Errno::ENOMEM);
        }
        let start = s.next;
        loop {
            let id = s.next;
            s.next = if id >= TOP_ID { RESTART_ID } else { id + 1 };
            if let std::collections::hash_map::Entry::Vacant(slot) = s.by_local.entry(id) {
                slot.insert(global);
                s.by_global.insert(global, id);
                return Ok(id);
            }
            if s.next == start {
                return Err(Errno::EAGAIN);
            }
        }
    }

    /// Takes the process of table ID `global` out of this namespace and its ancestors, at a
    /// process's or a thread's end: IDs are given cyclically, so none is given back and the next
    /// process takes the next number. The end of a namespace's process 1 ends the namespace.
    pub fn detach(&self, global: i32) {
        self.detach_all(global, false);
    }

    /// Takes back the IDs of a clone or spawn that failed before its task ran: an ID that was
    /// the last given is given back.
    pub fn give_back(&self, global: i32) {
        self.detach_all(global, true);
    }

    fn detach_all(&self, global: i32, give_back: bool) {
        let mut ns = Some(self);
        while let Some(n) = ns {
            if n.is_first() {
                break;
            }
            n.detach_here(global, give_back);
            ns = n.parent.as_deref();
        }
    }

    fn detach_here(&self, global: i32, give_back: bool) {
        let mut s = self.state.lock();
        if let Some(local) = s.by_global.remove(&global) {
            s.by_local.remove(&local);
            if local == 1 {
                s.init_ended = true;
            }
            if give_back && s.next == local + 1 {
                s.next = local;
            }
        }
    }

    /// The ID of table ID `global` in this namespace.
    pub fn local_id(&self, global: i32) -> Option<i32> {
        if self.is_first() {
            return Some(global);
        }
        self.state.lock().by_global.get(&global).copied()
    }

    /// The table ID of ID `local` of this namespace.
    pub fn global_id(&self, local: i32) -> Option<i32> {
        if self.is_first() {
            return Some(local);
        }
        self.state.lock().by_local.get(&local).copied()
    }

    /// Marks the namespace dead at its process 1's end: it takes no process after.
    pub fn mark_init_ended(&self) {
        if !self.is_first() {
            self.state.lock().init_ended = true;
        }
    }

    /// Whether this namespace is `ancestor` or lies below it.
    pub fn is_or_below(&self, ancestor: &PidNamespace) -> bool {
        let mut at = Some(self);
        while let Some(ns) = at {
            if std::ptr::eq(ns, ancestor) {
                return true;
            }
            at = ns.parent.as_deref();
        }
        false
    }

    /// Whether the namespace's process 1 ended.
    pub fn init_ended(&self) -> bool {
        !self.is_first() && self.state.lock().init_ended
    }

    /// Processes in this namespace (0 for the first, whose IDs are the table's).
    pub fn members(&self) -> usize {
        if self.is_first() {
            0
        } else {
            self.state.lock().by_local.len()
        }
    }
}

impl Drop for PidNamespace {
    fn drop(&mut self) {
        if let Some(live) = &self.live {
            live.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

impl fmt::Debug for PidNamespace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PidNamespace")
            .field("level", &self.level)
            .finish()
    }
}

#[cfg(test)]
#[path = "pidns.test.rs"]
mod tests;

//! Tokens: a credential token names a sender to a receive; a file token carries an open file of
//! the sentry through the guest's queue. The files in flight are collected as the kernel collects
//! its own: a look drops the tokens no process can receive.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use super::socket::{Identity, Socket, UnixHalf};
use crate::fs::fd::OpenFile;
use crate::map::{FastMap, fast_map};
use crate::platform::{Host, HostFd, POLLHUP, PollEntry, SysResult};

/// A real file's device and inode.
pub type Key = (u64, u64);

/// Senders with a live token at most.
pub const SENDERS: usize = 256;
/// Former tokens kept open at most.
pub const FORMER: usize = 1024;

/// The credential tokens: a sender to its token and a token to its sender.
#[derive(Default)]
pub struct CredTokens {
    by_sender: FastMap<Identity, (HostFd, Key)>,
    by_key: FastMap<Key, Identity>,
    order: VecDeque<Identity>,
    former: VecDeque<(HostFd, Key)>,
}

impl CredTokens {
    pub fn new() -> CredTokens {
        CredTokens {
            by_sender: fast_map(),
            by_key: fast_map(),
            order: VecDeque::new(),
            former: VecDeque::new(),
        }
    }

    /// The token of a sender, made at its first message. A new sender past 256 moves the oldest
    /// to the former tokens, which stay open and still name their senders; the oldest former
    /// token closes past 1,024.
    pub fn token(&mut self, host: &Arc<dyn Host>, id: Identity) -> SysResult<HostFd> {
        if let Some((fd, _)) = self.by_sender.get(&id) {
            return Ok(fd.clone());
        }
        let raw = host.net_token()?;
        let fd = HostFd::new(raw, Arc::clone(host));
        let key = host.net_file_key(raw)?;
        if self.order.len() >= SENDERS
            && let Some(old) = self.order.pop_front()
            && let Some(entry) = self.by_sender.remove(&old)
        {
            self.former.push_back(entry);
            if self.former.len() > FORMER
                && let Some((_, k)) = self.former.pop_front()
            {
                self.by_key.remove(&k);
            }
        }
        self.by_sender.insert(id, (fd.clone(), key));
        self.by_key.insert(key, id);
        self.order.push_back(id);
        Ok(fd)
    }

    /// The sender a token names.
    pub fn sender(&self, key: Key) -> Option<Identity> {
        self.by_key.get(&key).copied()
    }
}

impl fmt::Debug for CredTokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CredTokens")
            .field("senders", &self.by_sender.len())
            .field("former", &self.former.len())
            .finish()
    }
}

/// One file token: the write end of a pipe whose read end the sentry keeps with the open file.
pub struct FileToken {
    pub file: Arc<OpenFile>,
    pub read_end: HostFd,
    /// The sender's real uid.
    pub uid: u32,
    /// The Unix half whose queue takes the message.
    pub queue: Weak<UnixHalf>,
}

impl fmt::Debug for FileToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileToken")
            .field("read_end", &self.read_end.raw())
            .field("uid", &self.uid)
            .finish()
    }
}

/// The socket record of an open file, if it holds one.
pub fn socket_of(file: &OpenFile) -> Option<&Socket> {
    file.socket()
}

/// The Unix half of an open file's socket.
pub fn half_of(file: &OpenFile) -> Option<&Arc<UnixHalf>> {
    socket_of(file)?.half.as_ref()
}

/// The files in flight, under one lock of the sandbox.
#[derive(Default)]
pub struct Flight {
    tokens: FastMap<Key, FileToken>,
    users: FastMap<u32, u64>,
}

impl fmt::Debug for Flight {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Flight")
            .field("tokens", &self.tokens.len())
            .field("users", &self.users)
            .finish()
    }
}

fn add_count(half: Option<&Arc<UnixHalf>>, up: bool) {
    if let Some(h) = half {
        if up {
            h.tokens.fetch_add(1, Ordering::AcqRel);
        } else {
            h.tokens.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

impl Flight {
    pub fn new() -> Flight {
        Flight {
            tokens: fast_map(),
            users: fast_map(),
        }
    }

    /// The tokens of a real uid.
    pub fn count(&self, uid: u32) -> u64 {
        self.users.get(&uid).copied().unwrap_or(0)
    }

    pub fn len(&self) -> usize {
        self.tokens.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }

    /// Records a token and raises its counts. A token the key named before is the caller's to
    /// drop, with the lock released.
    pub fn add(&mut self, key: Key, token: FileToken) -> Option<FileToken> {
        *self.users.entry(token.uid).or_insert(0) += 1;
        add_count(half_of(&token.file), true);
        add_count(token.queue.upgrade().as_ref(), true);
        let old = self.tokens.insert(key, token)?;
        self.give_back(&old);
        Some(old)
    }

    fn give_back(&mut self, token: &FileToken) {
        if let Some(c) = self.users.get_mut(&token.uid) {
            *c -= 1;
            if *c == 0 {
                self.users.remove(&token.uid);
            }
        }
        add_count(half_of(&token.file), false);
        add_count(token.queue.upgrade().as_ref(), false);
    }

    /// The files in flight.
    pub fn files(&self) -> Vec<Arc<OpenFile>> {
        self.tokens.values().map(|t| Arc::clone(&t.file)).collect()
    }

    /// The open file a token names, for a peek, which leaves the token.
    pub fn peek(&self, key: Key) -> Option<Arc<OpenFile>> {
        self.tokens.get(&key).map(|t| Arc::clone(&t.file))
    }

    /// Takes a token out (a receive, a send that did not go through); its counts come back. The
    /// caller drops it with the lock released.
    pub fn take(&mut self, key: Key) -> Option<FileToken> {
        let t = self.tokens.remove(&key)?;
        self.give_back(&t);
        Some(t)
    }

    /// A look: the hung-up pass, then the unreachable pass. Answers the dropped tokens, to drop
    /// with the lock released, and whether the look flag must be set again.
    pub fn look(&mut self, host: &dyn Host) -> (Vec<FileToken>, bool) {
        let mut dropped = Vec::new();
        // The hung-up pass: one poll with no wait over every read end.
        if !self.tokens.is_empty() {
            let keys: Vec<Key> = self.tokens.keys().copied().collect();
            let mut fds: Vec<PollEntry> = keys
                .iter()
                .map(|k| PollEntry {
                    fd: self.tokens[k].read_end.raw(),
                    events: 0,
                    revents: 0,
                })
                .collect();
            if host.poll(&mut fds, Some(0)).is_ok() {
                for (k, e) in keys.iter().zip(&fds) {
                    if e.revents & POLLHUP != 0
                        && let Some(t) = self.take(*k)
                    {
                        dropped.push(t);
                    }
                }
            }
        }
        // The unreachable pass.
        let unreach = self.unreachable();
        for k in unreach {
            if let Some(t) = self.take(k) {
                dropped.push(t);
            }
        }
        let again = dropped
            .iter()
            .any(|t| half_of(&t.file).is_some_and(|h| h.tokens.load(Ordering::Acquire) > 0));
        (dropped, again)
    }

    /// The tokens listed under a queue no held socket reaches. Each token is judged before any
    /// is dropped.
    fn unreachable(&self) -> Vec<Key> {
        let ptr = |f: &Arc<OpenFile>| Arc::as_ptr(f) as usize;
        // 1. The tokens that name each open file.
        let mut names: FastMap<usize, usize> = fast_map();
        for t in self.tokens.values() {
            *names.entry(ptr(&t.file)).or_insert(0) += 1;
        }
        // 2. A Unix socket is unheld when its holders are the tokens that name it.
        let unheld_file = |f: &Arc<OpenFile>| {
            half_of(f).is_some() && Arc::strong_count(f) == names.get(&ptr(f)).copied().unwrap_or(0)
        };
        if !self.tokens.values().any(|t| unheld_file(&t.file)) {
            return Vec::new();
        }
        // The queue's socket: unheld when its open file is held by tokens alone.
        let queue_of = |t: &FileToken| -> Option<usize> {
            let half = t.queue.upgrade()?;
            let weak = half.file.get()?;
            let p = weak.as_ptr() as usize;
            let holders = weak.strong_count();
            (holders > 0 && holders == names.get(&p).copied().unwrap_or(0)).then_some(p)
        };
        // 3. List each token under an unheld queue; a token of a held or unknown queue reaches
        //    the unheld socket it names.
        let mut listed: FastMap<usize, Vec<Key>> = fast_map();
        let mut edges: FastMap<usize, Vec<usize>> = fast_map();
        let mut reached: FastMap<usize, ()> = fast_map();
        for (k, t) in &self.tokens {
            let named = unheld_file(&t.file).then(|| ptr(&t.file));
            match queue_of(t) {
                Some(q) => {
                    listed.entry(q).or_default().push(*k);
                    if let Some(n) = named {
                        edges.entry(q).or_default().push(n);
                    }
                }
                None => {
                    if let Some(n) = named {
                        reached.insert(n, ());
                    }
                }
            }
        }
        // 4. The walk.
        let mut stack: Vec<usize> = reached.keys().copied().collect();
        while let Some(s) = stack.pop() {
            for &n in edges.get(&s).map_or(&[][..], Vec::as_slice) {
                if reached.insert(n, ()).is_none() {
                    stack.push(n);
                }
            }
        }
        // 5. Every token listed under a queue that was not reached.
        listed
            .into_iter()
            .filter(|(q, _)| !reached.contains_key(q))
            .flat_map(|(_, keys)| keys)
            .collect()
    }
}

#[cfg(test)]
#[path = "tokens.test.rs"]
mod tests;

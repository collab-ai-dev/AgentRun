//! The namespace of a volume and its books: which node holds which cache file, what the cache
//! owes the store, and what the journal still has to say.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use ahash::AHashMap;

use super::{Attributes, DIR_MODE, Kind, MAX_NAME, ROOT, Time};
use crate::journal::{Entries, Entry};
use crate::store::{Replaces, StoredObject};

/// The cookie of a directory's first entry after `.` and `..`.
const FIRST_COOKIE: u64 = 3;

/// The wait after a change's first failure; each further one doubles it.
const FIRST_RETRY: Duration = Duration::from_secs(5);

/// The longest wait between two tries of a change.
const LAST_RETRY: Duration = Duration::from_secs(300);

/// The start of a name a client gives a file it removes while it holds it open. It removes the
/// file under that name once it closes it.
const HELD_OPEN: &str = ".nfs";

/// When a change that failed is tried again.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Retry {
    failures: u32,
    at: Option<Instant>,
}

impl Retry {
    pub(super) fn is_due(&self, now: Instant) -> bool {
        self.at.is_none_or(|at| now >= at)
    }

    pub(super) fn failed(&mut self) {
        let wait = FIRST_RETRY * 2u32.saturating_pow(self.failures.min(16));
        self.failures += 1;
        self.at = Some(Instant::now() + wait.min(LAST_RETRY));
    }
}

/// An object to delete.
#[derive(Clone, Debug, Default)]
pub(super) struct Doomed {
    pub(super) etag: Option<String>,
    /// The node whose bytes the object holds: they are stored under its new key first.
    pub(super) after: Option<u64>,
    pub(super) retry: Retry,
}

/// The attributes a node had before its last change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Before {
    pub size: u64,
    pub mtime: Time,
    pub ctime: Time,
}

#[derive(Debug)]
pub(super) struct Node {
    pub(super) parent: u64,
    pub(super) name: String,
    pub(super) kind: Kind,
    /// The node's place in its directory's listing: it never changes while the name stays.
    cookie: u64,
    pub(super) children: BTreeMap<String, u64>,
    pub(super) by_cookie: BTreeMap<u64, u64>,
    next_cookie: u64,
    subdirectories: u32,
    pub(super) size: u64,
    pub(super) mode: u32,
    pub(super) uid: u32,
    pub(super) gid: u32,
    pub(super) atime: Time,
    pub(super) mtime: Time,
    pub(super) ctime: Time,
    pub(super) before: Option<Before>,
    /// The store holds an object under the node's key: a version of the file, a file that had
    /// the name before it, or the directory's marker.
    pub(super) stored: bool,
    /// That object's tag.
    pub(super) etag: Option<String>,
    /// When the store took that object, where it names no tag.
    pub(super) stored_at: Option<Time>,
    /// The node whose bytes that object holds: they are stored under its new key before this
    /// file replaces them.
    pub(super) after: Option<u64>,
    /// The store holds the file's bytes only under a key it was renamed from.
    pub(super) moved: bool,
    /// The cache file holding the whole file.
    pub(super) blob: Option<u64>,
    /// The bytes of it the disk may hold: a hole is none.
    pub(super) held: u64,
    /// The calls that work on the cache file: it stays.
    pub(super) pins: u32,
    /// The write generation the store lacks; 0 where the store has the file as the cache does.
    pub(super) owed: u64,
    /// Since when the store lacks a write.
    pub(super) owed_since: Option<Instant>,
    /// The last write.
    pub(super) written: Option<Instant>,
    pub(super) retry: Retry,
    /// The last use, for the cache's eviction.
    used: u64,
    /// An exclusive create's verifier.
    pub(super) verifier: Option<[u8; 8]>,
}

impl Node {
    fn new(kind: Kind, mode: u32, at: Time) -> Node {
        Node {
            parent: ROOT,
            name: String::new(),
            kind,
            cookie: 0,
            children: BTreeMap::new(),
            by_cookie: BTreeMap::new(),
            next_cookie: FIRST_COOKIE,
            subdirectories: 0,
            size: 0,
            mode,
            uid: 0,
            gid: 0,
            atime: at,
            mtime: at,
            ctime: at,
            before: None,
            stored: false,
            etag: None,
            stored_at: None,
            after: None,
            moved: false,
            blob: None,
            held: 0,
            pins: 0,
            owed: 0,
            owed_since: None,
            written: None,
            retry: Retry::default(),
            used: 0,
            verifier: None,
        }
    }

    /// Records what the node was before a change of its content.
    pub(super) fn change(&mut self, now: Time) {
        self.before = Some(Before {
            size: self.shown_size(),
            mtime: self.mtime,
            ctime: self.ctime,
        });
        self.mtime = now;
        self.ctime = now;
    }

    fn shown_size(&self) -> u64 {
        match self.kind {
            Kind::Dir => 4096,
            Kind::File => self.size,
        }
    }

    pub(super) fn attributes(&self, id: u64) -> Attributes {
        Attributes {
            kind: self.kind,
            mode: self.mode,
            nlink: match self.kind {
                Kind::File => 1,
                Kind::Dir => 2 + self.subdirectories,
            },
            uid: self.uid,
            gid: self.gid,
            size: self.shown_size(),
            fileid: id,
            atime: self.atime,
            mtime: self.mtime,
            ctime: self.ctime,
        }
    }

    /// What an upload of the file replaces.
    pub(super) fn replaces(&self) -> Replaces {
        if self.stored {
            Replaces::Object(self.etag.clone())
        } else {
            Replaces::Nothing
        }
    }

    /// Whether the client holds the file open under a name it made for its removal.
    pub(super) fn is_held_open(&self) -> bool {
        self.name.starts_with(HELD_OPEN)
    }

    /// Takes `object` as what the store holds under the file's key.
    pub(super) fn shows(&mut self, object: &StoredObject, now: Time) {
        self.change(now);
        self.size = object.size;
        if let Some(at) = object.modified {
            self.mtime = Time::of(at);
        }
        self.stored = true;
        self.etag.clone_from(&object.etag);
        self.stored_at = object.modified.map(Time::of);
    }
}

#[derive(Debug, Default)]
pub(super) struct State {
    pub(super) nodes: AHashMap<u64, Node>,
    /// The mode of a file that the store tells of.
    file_mode: u32,
    next_id: u64,
    next_blob: u64,
    tick: u64,
    generation: u64,
    clock: Time,
    /// The bytes the cache's files hold, and those of the files the store lacks.
    pub(super) cached: u64,
    pub(super) owed_bytes: u64,
    /// The cached files the store has too, by their last use.
    pub(super) clean: BTreeMap<u64, u64>,
    /// The files the store lacks.
    pub(super) owing: BTreeSet<u64>,
    pub(super) deletes: BTreeMap<String, Doomed>,
    pub(super) markers: BTreeMap<String, Retry>,
    /// The keys whose entry the journal does not say yet.
    pub(super) unsaved: BTreeSet<String>,
    /// While the store is listed, the keys whose entry changed since the listing began: what it
    /// says of them may be older than what this server knows.
    pub(super) touched: Option<BTreeSet<String>>,
    /// The cache files no node names, which the journal may still name.
    pub(super) unlinked: Vec<u64>,
    /// How many files gave way to another writer's version of them.
    pub(super) conflicts: u64,
}

impl State {
    /// An empty namespace: the root alone.
    pub(super) fn new(file_mode: u32) -> State {
        let mut state = State {
            file_mode,
            next_id: ROOT + 1,
            ..State::default()
        };
        let mut root = Node::new(Kind::Dir, DIR_MODE, Time::now());
        root.stored = true;
        state.nodes.insert(ROOT, root);
        state
    }

    /// The time of a change: later than every earlier change's, so a client that compares two
    /// times sees each of them.
    pub(super) fn now(&mut self) -> Time {
        let now = Time::now();
        self.clock = if now > self.clock {
            now
        } else {
            self.clock.next()
        };
        self.clock
    }

    pub(super) fn new_blob(&mut self) -> u64 {
        self.next_blob += 1;
        self.next_blob - 1
    }

    // ---- the tree

    pub(super) fn insert(&mut self, parent: u64, name: &str, kind: Kind, at: Time) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        let mode = match kind {
            Kind::Dir => DIR_MODE,
            Kind::File => self.file_mode,
        };
        self.nodes.insert(id, Node::new(kind, mode, at));
        self.attach(id, parent, name);
        id
    }

    /// Gives node `id` the name `name` in `parent`, at the end of its listing.
    pub(super) fn attach(&mut self, id: u64, parent: u64, name: &str) {
        let is_dir = self.nodes.get(&id).is_some_and(|n| n.kind == Kind::Dir);
        let mut cookie = 0;
        if let Some(dir) = self.nodes.get_mut(&parent) {
            cookie = dir.next_cookie;
            dir.next_cookie += 1;
            dir.children.insert(name.to_owned(), id);
            dir.by_cookie.insert(cookie, id);
            dir.subdirectories += u32::from(is_dir);
        }
        if let Some(node) = self.nodes.get_mut(&id) {
            node.parent = parent;
            node.cookie = cookie;
            name.clone_into(&mut node.name);
        }
    }

    /// Takes node `id` out of its directory.
    pub(super) fn detach(&mut self, id: u64) {
        let Some(node) = self.nodes.get(&id) else {
            return;
        };
        let (parent, cookie, name) = (node.parent, node.cookie, node.name.clone());
        let is_dir = node.kind == Kind::Dir;
        if let Some(dir) = self.nodes.get_mut(&parent)
            && dir.by_cookie.remove(&cookie).is_some()
        {
            dir.children.remove(&name);
            dir.subdirectories -= u32::from(is_dir);
        }
    }

    /// Removes node `id` and everything under it.
    pub(super) fn unlink(&mut self, id: u64) {
        self.detach(id);
        let mut left = vec![id];
        while let Some(id) = left.pop() {
            self.drop_blob(id);
            self.owing.remove(&id);
            if let Some(node) = self.nodes.remove(&id) {
                left.extend(node.children.into_values());
            }
        }
    }

    /// The directory at `path` (`a/b`), made where missing; `None` where a file is in the way.
    pub(super) fn make_dirs(&mut self, path: &str, at: Time) -> Option<u64> {
        let mut at_id = ROOT;
        for segment in path.split('/').filter(|s| !s.is_empty()) {
            let existing = self.nodes.get(&at_id)?.children.get(segment).copied();
            at_id = match existing {
                Some(id) if self.nodes.get(&id)?.kind == Kind::Dir => id,
                Some(_) => return None,
                None => self.insert(at_id, segment, Kind::Dir, at),
            };
        }
        Some(at_id)
    }

    /// Adds what a listing names. A key that a name of the tree cannot carry, or that has a file
    /// for a directory, is not served: `false`.
    pub(super) fn add_listed(&mut self, object: &StoredObject) -> bool {
        if !is_servable(&object.key) {
            return false;
        }
        let at = object.modified.map_or_else(Time::now, Time::of);
        if let Some(path) = object.key.strip_suffix('/') {
            let Some(dir) = self.make_dirs(path, at) else {
                return false;
            };
            if let Some(node) = self.nodes.get_mut(&dir) {
                node.stored = true;
            }
            return true;
        }
        let (dirs, name) = split_key(&object.key);
        let Some(parent) = self.make_dirs(dirs, at) else {
            return false;
        };
        let taken = |dir: &Node| dir.children.contains_key(name);
        if self.nodes.get(&parent).is_none_or(taken) {
            return false;
        }
        let id = self.insert(parent, name, Kind::File, at);
        if let Some(node) = self.nodes.get_mut(&id) {
            node.size = object.size;
            node.stored = true;
            node.etag.clone_from(&object.etag);
            node.stored_at = object.modified.map(Time::of);
        }
        true
    }

    pub(super) fn subtree(&self, id: u64) -> Vec<u64> {
        let mut all = vec![id];
        let mut at = 0;
        while let Some(id) = all.get(at) {
            if let Some(node) = self.nodes.get(id) {
                all.extend(node.children.values());
            }
            at += 1;
        }
        all
    }

    pub(super) fn is_within(&self, mut id: u64, ancestor: u64) -> bool {
        loop {
            if id == ancestor {
                return true;
            }
            match self.nodes.get(&id) {
                Some(node) if id != ROOT => id = node.parent,
                _ => return false,
            }
        }
    }

    /// Records a change of `dir`'s entries.
    pub(super) fn touch_dir(&mut self, dir: u64, now: Time) {
        if let Some(node) = self.nodes.get_mut(&dir) {
            node.change(now);
        }
    }

    // ---- keys

    /// The path of node `id` below the root.
    pub(super) fn path_of(&self, id: u64) -> Option<String> {
        let mut parts = Vec::new();
        let mut at = id;
        while at != ROOT {
            let node = self.nodes.get(&at)?;
            parts.push(node.name.as_str());
            at = node.parent;
        }
        parts.reverse();
        Some(parts.join("/"))
    }

    /// The key of node `id`: a file's path, or a directory's marker.
    pub(super) fn key_of(&self, id: u64) -> Option<String> {
        let mut key = self.path_of(id)?;
        if self.nodes.get(&id)?.kind == Kind::Dir {
            key.push('/');
        }
        Some(key)
    }

    /// The node at the path of `key`.
    pub(super) fn find(&self, key: &str) -> Option<u64> {
        let mut at = ROOT;
        for segment in key
            .trim_end_matches('/')
            .split('/')
            .filter(|s| !s.is_empty())
        {
            at = *self.nodes.get(&at)?.children.get(segment)?;
        }
        Some(at)
    }

    /// The file at `key`.
    pub(super) fn file_at(&self, key: &str) -> Option<u64> {
        let id = self.find(key).filter(|_| !key.ends_with('/'))?;
        (self.nodes.get(&id)?.kind == Kind::File).then_some(id)
    }

    /// Has node `id`, which just took its key, stand for the object the store still holds under
    /// it: a delete that is owed turns into the write that replaces it.
    pub(super) fn take_key(&mut self, id: u64) {
        let Some(key) = self.key_of(id) else { return };
        if let Some(doomed) = self.deletes.remove(&key)
            && let Some(node) = self.nodes.get_mut(&id)
        {
            node.stored = true;
            node.etag = doomed.etag;
            node.stored_at = None;
            if doomed.after == Some(id) {
                // It came back to the key that holds its own bytes.
                node.moved = false;
            } else {
                node.after = doomed.after;
            }
        }
        self.unsaved.insert(key);
    }

    /// Has node `id`, which is about to leave its key, give up the object the store holds under
    /// it. The object stays until the bytes in it are stored elsewhere: they are `by`'s where it
    /// keeps them under another key, and no one's where they are removed.
    pub(super) fn leave_key(&mut self, id: u64, by: Option<u64>) {
        let Some(key) = self.key_of(id) else { return };
        self.markers.remove(&key);
        if let Some(node) = self.nodes.get_mut(&id)
            && std::mem::take(&mut node.stored)
        {
            let etag = node.etag.take();
            let after = node.after.take().or(by);
            if after == Some(id) {
                node.moved = true;
            }
            let doomed = Doomed {
                etag,
                after,
                retry: Retry::default(),
            };
            self.deletes.insert(key.clone(), doomed);
        }
        self.unsaved.insert(key);
    }

    /// The node `after` names, while the store holds its bytes only in the object that waits.
    pub(super) fn awaited(&self, after: Option<u64>) -> Option<u64> {
        after.filter(|id| self.nodes.get(id).is_some_and(|node| node.moved))
    }

    /// Whether the files that `id` waits for wait for `id`: names were swapped.
    pub(super) fn waits_for_itself(&self, id: u64) -> bool {
        let mut at = id;
        for _ in 0..=self.owing.len() {
            let after = self.nodes.get(&at).and_then(|node| node.after);
            match self.awaited(after) {
                Some(next) if next == id => return true,
                Some(next) => at = next,
                None => return false,
            }
        }
        false
    }

    /// After a directory lost its last entry: one the store implied by its keys alone gets a
    /// marker, so it stays.
    pub(super) fn keep_if_emptied(&mut self, dir: u64) {
        let emptied =
            |node: &Node| node.kind == Kind::Dir && node.children.is_empty() && !node.stored;
        if dir != ROOT
            && self.nodes.get(&dir).is_some_and(emptied)
            && let Some(marker) = self.key_of(dir)
        {
            self.markers.entry(marker.clone()).or_default();
            self.unsaved.insert(marker);
        }
    }

    /// Removes directory `id` where nothing keeps it: no entry, no marker the store has or is
    /// owed. Answers the directory it was in.
    pub(super) fn remove_if_gone(&mut self, id: u64) -> Option<u64> {
        let node = self.nodes.get(&id).filter(|_| id != ROOT)?;
        if node.kind != Kind::Dir || !node.children.is_empty() || node.stored {
            return None;
        }
        let parent = node.parent;
        if self.markers.contains_key(&self.key_of(id)?) {
            return None;
        }
        self.unlink(id);
        Some(parent)
    }

    // ---- the cache's files

    /// Gives node `id` a cache file that holds the whole file, `held` bytes of it on the disk.
    pub(super) fn hold(&mut self, id: u64, blob: u64, held: u64) {
        self.drop_blob(id);
        if let Some(node) = self.nodes.get_mut(&id) {
            node.blob = Some(blob);
        }
        self.set_held(id, held);
        self.used(id);
    }

    pub(super) fn set_held(&mut self, id: u64, held: u64) {
        if let Some(node) = self.nodes.get_mut(&id) {
            self.cached = self.cached - node.held + held;
            if node.owed != 0 {
                self.owed_bytes = self.owed_bytes - node.held + held;
            }
            node.held = held;
        }
    }

    /// Takes node `id`'s cache file from it; it is removed once the journal names it no more.
    pub(super) fn drop_blob(&mut self, id: u64) {
        self.set_held(id, 0);
        if let Some(node) = self.nodes.get_mut(&id)
            && let Some(blob) = node.blob.take()
        {
            self.clean.remove(&node.used);
            self.unlinked.push(blob);
        }
    }

    /// Records a use of node `id`.
    pub(super) fn used(&mut self, id: u64) {
        self.tick += 1;
        if let Some(node) = self.nodes.get_mut(&id) {
            self.clean.remove(&node.used);
            node.used = self.tick;
            if node.blob.is_some() && node.owed == 0 && node.stored {
                self.clean.insert(self.tick, id);
            }
        }
    }

    /// Has the store owed node `id`'s file as it is now.
    pub(super) fn owe(&mut self, id: u64, written: Option<Instant>) {
        self.generation += 1;
        let Some(node) = self.nodes.get_mut(&id) else {
            return;
        };
        let first = node.owed == 0;
        node.owed = self.generation;
        node.written = written;
        node.retry = Retry::default();
        if first {
            node.owed_since = Some(Instant::now());
            self.owed_bytes += node.held;
            self.owing.insert(id);
        }
        self.used(id);
        // The journal says of a file only that it is owed.
        if first && let Some(key) = self.key_of(id) {
            self.unsaved.insert(key);
        }
    }

    /// Has the store hold node `id`'s file as the cache does.
    pub(super) fn settle(&mut self, id: u64) {
        if let Some(node) = self.nodes.get_mut(&id)
            && node.owed != 0
        {
            node.owed = 0;
            node.owed_since = None;
            self.owed_bytes -= node.held;
            self.owing.remove(&id);
        }
        self.used(id);
    }

    // ---- the journal

    /// How many entries the cache owes the store.
    pub(super) fn owed(&self) -> usize {
        self.owing.len() + self.deletes.len() + self.markers.len()
    }

    /// What the cache owes the store under `key`.
    pub(super) fn entry_of(&self, key: &str) -> Option<Entry> {
        if let Some(doomed) = self.deletes.get(key) {
            return Some(Entry::Delete {
                etag: doomed.etag.clone(),
                after: self.awaited_blob(doomed.after),
            });
        }
        if self.markers.contains_key(key) {
            return Some(Entry::Marker);
        }
        self.upload_of(self.file_at(key)?)
    }

    fn upload_of(&self, id: u64) -> Option<Entry> {
        let node = self.nodes.get(&id).filter(|node| node.owed != 0)?;
        Some(Entry::Upload {
            blob: node.blob?,
            replaces: node.stored,
            etag: node.etag.clone(),
            after: self.awaited_blob(node.after),
            moved: node.moved,
        })
    }

    fn awaited_blob(&self, after: Option<u64>) -> Option<u64> {
        self.nodes.get(&self.awaited(after)?)?.blob
    }

    /// Everything the cache owes the store.
    pub(super) fn entries(&self) -> Vec<(String, Entry)> {
        let keys = self.deletes.keys().chain(self.markers.keys());
        let mut all: Vec<(String, Entry)> = keys
            .filter_map(|key| Some((key.clone(), self.entry_of(key)?)))
            .collect();
        all.extend(
            self.owing
                .iter()
                .filter_map(|id| Some((self.key_of(*id)?, self.upload_of(*id)?))),
        );
        all
    }

    /// Lays over the listed namespace what a journal says the store is owed. `length` tells how
    /// long a cache file is. Answers the keys whose cache file is gone.
    pub(super) fn adopt(
        &mut self,
        entries: &Entries,
        length: impl Fn(u64) -> Option<u64>,
    ) -> Vec<String> {
        let now = self.now();
        let mut lost = Vec::new();
        let mut by_blob = BTreeMap::new();
        let markers = entries.iter().filter(|(_, e)| **e == Entry::Marker);
        self.markers = markers
            .map(|(key, _)| (key.clone(), Retry::default()))
            .collect();
        let mut thinned = Vec::new();
        for (key, entry) in entries {
            if !matches!(entry, Entry::Delete { .. }) {
                continue;
            }
            if let Some(id) = self.file_at(key) {
                thinned.extend(self.nodes.get(&id).map(|file| file.parent));
                self.unlink(id);
            } else if key.ends_with('/')
                && let Some(id) = self.find(key)
                && let Some(dir) = self.nodes.get_mut(&id)
            {
                dir.stored = false;
                thinned.push(id);
            }
        }
        // A directory that its last entry left, and that the guest did not keep, went too.
        while let Some(id) = thinned.pop() {
            if let Some(parent) = self.remove_if_gone(id) {
                thinned.push(parent);
            }
        }
        // Where a file had the directory's name before, it is gone by now.
        for key in self.markers.keys().cloned().collect::<Vec<_>>() {
            if self.make_dirs(&key, now).is_none() {
                self.markers.remove(&key);
            }
        }
        for (key, entry) in entries {
            let Entry::Upload { blob, moved, .. } = entry else {
                continue;
            };
            self.next_blob = self.next_blob.max(blob + 1);
            let Some(size) = length(*blob) else {
                lost.push(key.clone());
                continue;
            };
            let (dirs, name) = split_key(key);
            let id = match self.file_at(key) {
                Some(id) => id,
                None => match self.make_dirs(dirs, now) {
                    Some(dir) if self.find(key).is_none() => {
                        self.insert(dir, name, Kind::File, now)
                    }
                    _ => {
                        lost.push(key.clone());
                        continue;
                    }
                },
            };
            if let Some(node) = self.nodes.get_mut(&id) {
                node.size = size;
                node.moved = *moved;
            }
            self.hold(id, *blob, size);
            self.owe(id, None);
            by_blob.insert(*blob, id);
        }
        let node_of = |after: &Option<u64>| after.and_then(|blob| by_blob.get(&blob).copied());
        for (key, entry) in entries {
            match entry {
                Entry::Delete { etag, after } => {
                    let doomed = Doomed {
                        etag: etag.clone(),
                        after: node_of(after),
                        retry: Retry::default(),
                    };
                    self.deletes.insert(key.clone(), doomed);
                }
                Entry::Upload {
                    blob,
                    replaces,
                    etag,
                    after,
                    ..
                } => {
                    if let Some(node) = by_blob.get(blob).and_then(|id| self.nodes.get_mut(id)) {
                        node.stored = *replaces;
                        node.etag.clone_from(etag);
                        node.after = node_of(after);
                    }
                }
                Entry::Marker => {}
            }
        }
        lost
    }
}

/// A key's directories and its last name.
pub(super) fn split_key(key: &str) -> (&str, &str) {
    key.rsplit_once('/').unwrap_or(("", key))
}

/// Whether every name of `key` is one the tree carries: `a//b` and `a/../b` are keys of a store
/// and no path.
pub(super) fn is_servable(key: &str) -> bool {
    let path = key.strip_suffix('/').unwrap_or(key);
    path.split('/').all(valid_name)
}

/// Whether `name` is a name the store's keys can carry.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name.len() <= MAX_NAME
        && !name.bytes().any(|b| b == b'/' || b == 0)
}

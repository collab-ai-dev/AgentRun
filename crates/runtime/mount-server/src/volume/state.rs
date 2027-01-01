//! The namespace of a volume and its books: which node holds which cache file, what the cache
//! owes the store, and what the cache's logs still have to say.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use ahash::AHashMap;

use super::cached::{Base, Cached, Grid, Part};
use super::listing::{Coming, Listing};
use super::look::{Looked, Walk, Way};
use super::markers::Markers;
use super::{Attributes, DIR_MODE, Kind, LINK_MODE, MAX_LINK, MAX_NAME, ROOT, Time};
use crate::journal::{Entries, Entry, From as FromObject};
use crate::nodes::{Kept, Nodes, Own, Place, id_of, usual_home};
use crate::stated::Stated;
use crate::store::{Replaces, StoredObject, Tag};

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
    pub(super) etag: Option<Tag>,
    /// The node whose bytes the object holds: they are stored under its new key first.
    pub(super) after: Option<u64>,
    /// An upload to the key ended without an answer: the object may be that one.
    pub(super) doubt: bool,
    /// Without that upload there is no object.
    pub(super) absent: bool,
    pub(super) retry: Retry,
}

/// What this server knows of a node's mode, owner and times.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Said {
    /// They are as its object says them, or as a client set them.
    #[default]
    Known,
    /// Its object was not read for them.
    Unread,
    /// They were known, and its object was stored again since.
    Old,
}

/// Which of a node's mode, owner and times.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Fields(u8);

impl Fields {
    pub(super) const MODE: Fields = Fields(1);
    pub(super) const UID: Fields = Fields(2);
    pub(super) const GID: Fields = Fields(4);
    pub(super) const MTIME: Fields = Fields(8);
    pub(super) const ATIME: Fields = Fields(16);

    pub(super) fn has(self, field: Fields) -> bool {
        self.0 & field.0 != 0
    }

    pub(super) fn add(&mut self, fields: Fields) {
        self.0 |= fields.0;
    }

    fn remove(&mut self, field: Fields) {
        self.0 &= !field.0;
    }

    pub(super) fn is_empty(self) -> bool {
        self.0 == 0
    }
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
    pub(super) children: BTreeMap<String, u64>,
    /// The entries in the order a listing answers them, each one's ID its cookie: an entry
    /// keeps its place in the listing, under any name and after a restart of the server.
    pub(super) listed: BTreeSet<u64>,
    subdirectories: u32,
    /// What this server knows of a directory's entries.
    pub(super) list: Option<Box<Listing>>,
    /// The directory whose listing gave the node its ID, 0 where none did: its handle says it.
    pub(super) home: u64,
    /// The log of the nodes has a line for the node at its place.
    logged: bool,
    pub(super) size: u64,
    pub(super) mode: u32,
    pub(super) uid: u32,
    pub(super) gid: u32,
    pub(super) atime: Time,
    pub(super) mtime: Time,
    pub(super) ctime: Time,
    pub(super) before: Option<Before>,
    pub(super) said: Said,
    /// What a client set of the mode, the owner and the times, and the store lacks.
    pub(super) set: Fields,
    /// The store holds an object under the node's key: a version of the file, a file that had
    /// the name before it, or the directory's marker.
    pub(super) stored: bool,
    /// That object's tag.
    pub(super) etag: Option<Tag>,
    /// When the store took that object, as its listing says it.
    pub(super) stored_at: Option<Time>,
    /// The node whose bytes that object holds: they are stored under its new key before this
    /// file replaces them.
    pub(super) after: Option<u64>,
    /// The store holds the file's bytes only under a key it was renamed from.
    pub(super) moved: bool,
    /// An upload to the node's key ended without an answer: the object under it may be that one.
    pub(super) doubt: bool,
    /// The write of an upload is on its way: the object under the key may be it already.
    pub(super) landing: bool,
    /// Where the bytes are that the cache lacks; none where it lacks nothing.
    pub(super) base: Option<Base>,
    /// The file in the cache; without it the store has the file, whole and unchanged.
    pub(super) cached: Option<Cached>,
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
            children: BTreeMap::new(),
            listed: BTreeSet::new(),
            subdirectories: 0,
            list: (kind == Kind::Dir).then(Box::default),
            home: 0,
            logged: false,
            size: 0,
            mode,
            uid: 0,
            gid: 0,
            atime: at,
            mtime: at,
            ctime: at,
            before: None,
            said: Said::Known,
            set: Fields::default(),
            stored: false,
            etag: None,
            stored_at: None,
            after: None,
            moved: false,
            doubt: false,
            landing: false,
            base: None,
            cached: None,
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
        self.restate(now);
        self.mtime = now;
        self.set.remove(Fields::MTIME);
    }

    /// Records what the node was before a change of its mode, its owner, its times or its name.
    pub(super) fn restate(&mut self, now: Time) {
        self.before = Some(Before {
            size: self.shown_size(),
            mtime: self.mtime,
            ctime: self.ctime,
        });
        self.ctime = now;
    }

    pub(super) fn is_dir(&self) -> bool {
        self.kind == Kind::Dir
    }

    /// Whether it is a directory of which this server knows every entry.
    pub(super) fn is_listed(&self) -> bool {
        self.list.as_ref().is_some_and(|list| list.at.is_some())
    }

    // ---- what the metadata of the store's objects say

    pub(super) fn is_known(&self) -> bool {
        self.said == Said::Known
    }

    /// Whether its kind is known without its object: a link's target is short, and not empty.
    pub(super) fn has_sure_kind(&self) -> bool {
        self.is_known() || self.is_dir() || self.size == 0 || self.size > MAX_LINK as u64
    }

    /// The object of the node was stored again since it was read.
    pub(super) fn is_old(&mut self) {
        if self.is_known() {
            self.said = Said::Old;
        }
    }

    /// Takes in what the node's object says of it, but for what a client set since; `modified` is
    /// when that object was stored, and `mode` what an object that says none has.
    pub(super) fn learn(&mut self, stated: &Stated, modified: Option<Time>, mode: u32, now: Time) {
        let was = (self.kind, self.mode, self.uid, self.gid, self.mtime);
        let is_written = self.owed != 0 && !self.is_untouched();
        if !self.is_dir() && !is_written {
            let is_link = stated.link && (1..=MAX_LINK as u64).contains(&self.size);
            self.kind = if is_link { Kind::Link } else { Kind::File };
        }
        if !self.set.has(Fields::MODE) {
            self.mode = stated.mode.unwrap_or(mode);
        }
        if !self.set.has(Fields::UID) {
            self.uid = stated.uid.unwrap_or(0);
        }
        if !self.set.has(Fields::GID) {
            self.gid = stated.gid.unwrap_or(0);
        }
        if !self.set.has(Fields::MTIME) && !is_written {
            self.mtime = stated.mtime.or(modified).unwrap_or(self.mtime);
        }
        if !self.set.has(Fields::ATIME) {
            self.atime = stated.atime.unwrap_or(self.mtime);
        }
        let is = (self.kind, self.mode, self.uid, self.gid, self.mtime);
        if self.said == Said::Old && was != is {
            self.ctime = now;
        }
        self.said = Said::Known;
    }

    /// What the journal says of the node: what its object does not.
    fn stated(&self) -> Stated {
        let owner = if self.is_known() {
            Fields(Fields::MODE.0 | Fields::UID.0 | Fields::GID.0)
        } else {
            Fields::default()
        };
        self.fields(Fields(self.set.0 | owner.0))
    }

    /// What an upload of the whole node says of it: a directory has its times from what is in it
    /// unless a client set them.
    pub(super) fn all_stated(&self) -> Stated {
        match self.kind {
            Kind::Dir => self.stated(),
            _ => self.fields(Fields(u8::MAX)),
        }
    }

    /// What a client set of it, and the store lacks.
    pub(super) fn fields_set(&self) -> Stated {
        self.fields(self.set)
    }

    fn fields(&self, fields: Fields) -> Stated {
        Stated {
            link: self.kind == Kind::Link,
            mode: fields.has(Fields::MODE).then_some(self.mode),
            uid: fields.has(Fields::UID).then_some(self.uid),
            gid: fields.has(Fields::GID).then_some(self.gid),
            mtime: fields.has(Fields::MTIME).then_some(self.mtime),
            atime: fields.has(Fields::ATIME).then_some(self.atime),
        }
    }

    /// Takes over what the journal of an earlier server says of the node.
    fn take_stated(&mut self, stated: &Stated) {
        if stated.link {
            self.kind = Kind::Link;
        }
        let mut set = Fields::default();
        let mut take = |field, is_there: bool| {
            if is_there {
                set.add(field);
            }
        };
        take(Fields::MODE, stated.mode.is_some());
        take(Fields::UID, stated.uid.is_some());
        take(Fields::GID, stated.gid.is_some());
        take(Fields::MTIME, stated.mtime.is_some());
        take(Fields::ATIME, stated.atime.is_some());
        self.set = set;
        self.mode = stated.mode.unwrap_or(self.mode);
        self.uid = stated.uid.unwrap_or(self.uid);
        self.gid = stated.gid.unwrap_or(self.gid);
        self.mtime = stated.mtime.unwrap_or(self.mtime);
        self.atime = stated.atime.unwrap_or(self.atime);
    }

    fn shown_size(&self) -> u64 {
        match self.kind {
            Kind::Dir => 4096,
            Kind::File | Kind::Link => self.size,
        }
    }

    pub(super) fn attributes(&self, id: u64) -> Attributes {
        Attributes {
            kind: self.kind,
            mode: self.mode,
            nlink: match self.kind {
                Kind::Dir if self.is_listed() => 2 + self.subdirectories,
                // One that says how many directories it has not is asked for its entries.
                Kind::File | Kind::Link | Kind::Dir => 1,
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

    /// Whether the file is its base, byte for byte.
    pub(super) fn is_untouched(&self) -> bool {
        let owns = |cached: &Cached| cached.owns(0..cached.count());
        let base = self.base.as_ref();
        base.is_some_and(|base| base.limit == self.size && base.size == self.size)
            && !self.cached.as_ref().is_some_and(owns)
    }

    /// Whether the client holds the file open under a name it made for its removal.
    pub(super) fn is_held_open(&self) -> bool {
        is_held_open(&self.name)
    }

    /// Takes `object` as what the store holds under the file's key.
    pub(super) fn shows(&mut self, object: &StoredObject, now: Time) {
        self.change(now);
        self.size = object.size;
        if let Some(at) = object.modified {
            self.mtime = Time::of(at);
        }
        self.lies_in(object);
    }

    /// The file is the object under its key.
    pub(super) fn lies_in(&mut self, object: &StoredObject) {
        self.stored = true;
        self.etag.clone_from(&object.etag);
        self.stored_at = object.modified.map(Time::of);
        self.base = Some(Base {
            key: None,
            etag: object.etag.clone(),
            size: object.size,
            limit: object.size,
        });
    }
}

#[derive(Debug, Default)]
pub(super) struct State {
    pub(super) nodes: AHashMap<u64, Node>,
    /// The mode of a file whose object says none.
    pub(super) file_mode: u32,
    /// The objects of the store say the mode, the owner and the times of their files.
    pub(super) keeps: bool,
    /// The volume's root can have a marker, which says its mode and owner.
    pub(super) has_root: bool,
    /// The looks at objects that are on their way, and the clients that look at the entries of a
    /// directory one after the other.
    pub(super) looks: AHashMap<u64, Looked>,
    pub(super) walks: AHashMap<(u64, Way), Walk>,
    /// The listings of directories on their way that calls wait for.
    pub(super) listings: AHashMap<u64, Coming>,
    /// Every listing on its way, by its turn, and the keys that changed since, each with the last
    /// turn before its change: what the store says of them may be older than what this server
    /// knows.
    pub(super) turn: u64,
    pub(super) running: BTreeSet<u64>,
    pub(super) touched: BTreeMap<String, u64>,
    /// Until when the store is not asked again for what this server knows, after it failed.
    pub(super) away: Option<Instant>,
    /// How many nodes there may be before some are forgotten.
    pub(super) forget_at: usize,
    /// What the IDs of the nodes that clients make are taken from.
    seed: u64,
    made: u64,
    /// The lines of nodes that are not in memory, and their places by the ID: an earlier server of
    /// the session knew them, or this one forgot them. Each ID belongs to its node.
    pub(super) kept: Nodes,
    pub(super) absent: AHashMap<u64, Place>,
    grid: Grid,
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
    pub(super) markers: Markers,
    /// The keys whose entry the journal does not say yet.
    pub(super) unsaved: BTreeSet<String>,
    /// The nodes whose line the log of the nodes does not have yet, the places it has a line for
    /// that no node has any more, and how many lines it needs.
    unlogged: BTreeSet<u64>,
    left: Vec<Place>,
    pub(super) logged: usize,
    /// The cache files no node names, which the journal may still name.
    pub(super) unlinked: Vec<u64>,
    /// How many files gave way to another writer's version of them.
    pub(super) conflicts: u64,
}

impl State {
    /// An empty namespace: the root alone. What is then found of it gets back what `kept` says.
    /// It `keeps` a mode, an owner and times with the file's object.
    pub(super) fn new(
        file_mode: u32,
        (keeps, has_root): (bool, bool),
        grid: Grid,
        seed: u64,
        kept: Nodes,
    ) -> State {
        let mut state = State {
            file_mode,
            keeps,
            has_root,
            grid,
            seed,
            absent: kept
                .iter()
                .map(|(at, kept)| (kept.id, at.clone()))
                .collect(),
            logged: kept.len(),
            kept,
            ..State::default()
        };
        let mut root = Node::new(Kind::Dir, DIR_MODE, Time::now());
        root.stored = true;
        state.nodes.insert(ROOT, root);
        // No entry has an empty name: the place in itself is the root's own.
        state.take_kept(ROOT, &(ROOT, String::new()));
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

    // ---- the tree

    /// Adds the entry `name` of `parent` that the store or the journal tells of. It has the ID an
    /// earlier server gave it, so a client that holds its handle finds it.
    pub(super) fn insert(&mut self, parent: u64, name: &str, kind: Kind, at: Time) -> u64 {
        let place = (parent, name.to_owned());
        let line = self.kept.get(&place).copied();
        let kept = line
            .filter(|kept| kept.dir == (kind == Kind::Dir) && !self.nodes.contains_key(&kept.id));
        let usual = id_of(parent, name);
        let id = match kept {
            Some(kept) => kept.id,
            None if self.nodes.contains_key(&usual) || self.absent.contains_key(&usual) => {
                self.new_id()
            }
            None => usual,
        };
        self.add(id, parent, name, kind, at);
        if kept.is_some() {
            self.take_kept(id, &place);
            return id;
        }
        if let Some(node) = self.nodes.get_mut(&id) {
            node.home = usual_home(id, &place);
        }
        if id != usual {
            self.unlogged.insert(id);
        }
        if line.is_some() {
            // Another node had the place.
            self.leave_kept(place);
        }
        id
    }

    /// Adds the entry `name` of `parent` that a client makes: no handle of an earlier node of the
    /// name is its own.
    pub(super) fn insert_new(&mut self, parent: u64, name: &str, kind: Kind, at: Time) -> u64 {
        let id = self.new_id();
        self.add(id, parent, name, kind, at);
        self.unlogged.insert(id);
        id
    }

    fn new_id(&mut self) -> u64 {
        loop {
            self.made += 1;
            let id = id_of(self.seed, &self.made.to_string());
            if !self.nodes.contains_key(&id) && !self.absent.contains_key(&id) {
                return id;
            }
        }
    }

    /// What the listing of an object says of its node's mode, owner and times.
    fn unread(&self) -> Said {
        if self.keeps {
            Said::Unread
        } else {
            Said::Known
        }
    }

    fn add(&mut self, id: u64, parent: u64, name: &str, kind: Kind, at: Time) {
        let mode = match kind {
            Kind::Dir => DIR_MODE,
            Kind::Link => LINK_MODE,
            Kind::File => self.file_mode,
        };
        self.nodes.insert(id, Node::new(kind, mode, at));
        self.place(id, parent, name);
    }

    /// Gives node `id` back what the log of the nodes says of the node at `place`.
    fn take_kept(&mut self, id: u64, place: &Place) {
        if let Some(kept) = self.kept.remove(place) {
            self.absent.remove(&kept.id);
            if let Some(node) = self.nodes.get_mut(&id) {
                if let Some(own) = kept.own {
                    (node.mode, node.uid, node.gid) = (own.mode, own.uid, own.gid);
                }
                node.home = kept.home(place);
                node.logged = true;
                if let Some(list) = &mut node.list {
                    list.handed = true;
                }
            }
        }
    }

    /// Drops the line of the node at `place`, which is not in memory and is gone.
    fn leave_kept(&mut self, place: Place) {
        if let Some(kept) = self.kept.remove(&place) {
            self.absent.remove(&kept.id);
            self.logged -= 1;
            self.left.push(place);
        }
    }

    /// Drops the lines of what was in directory `dir` and is not in memory: it is gone. Those of
    /// what was below go with them.
    pub(super) fn leave_absent(&mut self, dir: u64) {
        let mut dirs = vec![dir];
        while let Some(dir) = dirs.pop() {
            let from = (dir, String::new());
            let lines = self.kept.range(from..).take_while(|(at, _)| at.0 == dir);
            let lines: Vec<_> = lines.map(|(at, kept)| (at.clone(), *kept)).collect();
            for (place, kept) in lines {
                self.leave_kept(place);
                if kept.dir && !self.nodes.contains_key(&kept.id) {
                    dirs.push(kept.id);
                }
            }
        }
    }

    /// Takes node `id`, which nothing here needs, out of memory. Its directory is not listed any
    /// more: it is found again as it was.
    pub(super) fn forget_node(&mut self, id: u64) {
        let Some(node) = self.nodes.get(&id) else {
            return;
        };
        let place = (node.parent, node.name.clone());
        let kept = self.kept_of(id, node).filter(|_| node.logged);
        let is_logged = node.logged;
        if let Some(node) = self.nodes.get_mut(&id) {
            node.logged = false;
        }
        self.displace(id);
        self.nodes.remove(&id);
        self.walks.remove(&(id, Way::Look));
        self.walks.remove(&(id, Way::Read));
        self.walks.remove(&(id, Way::List));
        match kept {
            Some(kept) => {
                self.kept.insert(place.clone(), kept);
                self.absent.insert(id, place);
            }
            None if is_logged => {
                self.logged -= 1;
                self.left.push(place);
            }
            None => {}
        }
    }

    /// Whether a line of node `id` is still to be written.
    pub(super) fn is_unlogged(&self, id: u64) -> bool {
        self.unlogged.contains(&id)
    }

    /// Clients know directory `id` by its handle from now on.
    pub(super) fn hand(&mut self, id: u64) {
        let list = self.nodes.get_mut(&id).and_then(|dir| dir.list.as_mut());
        if let Some(list) = list.filter(|list| !list.handed && id != ROOT) {
            list.handed = true;
            self.unlogged.insert(id);
        }
    }

    /// Gives node `id` the name `name` in `parent`.
    pub(super) fn attach(&mut self, id: u64, parent: u64, name: &str) {
        self.place(id, parent, name);
        self.unlogged.insert(id);
    }

    fn place(&mut self, id: u64, parent: u64, name: &str) {
        let is_dir = self.nodes.get(&id).is_some_and(|n| n.kind == Kind::Dir);
        let (below, unlisted) = self.counts(id);
        self.count(parent, below, unlisted);
        if let Some(dir) = self.nodes.get_mut(&parent) {
            dir.children.insert(name.to_owned(), id);
            dir.listed.insert(id);
            dir.subdirectories += u32::from(is_dir);
        }
        if let Some(node) = self.nodes.get_mut(&id) {
            node.parent = parent;
            name.clone_into(&mut node.name);
        }
    }

    /// Takes node `id` out of its directory.
    pub(super) fn detach(&mut self, id: u64) {
        let Some(node) = self.nodes.get_mut(&id) else {
            return;
        };
        if std::mem::take(&mut node.logged) {
            self.logged -= 1;
            self.left.push((node.parent, node.name.clone()));
        }
        self.displace(id);
    }

    fn displace(&mut self, id: u64) {
        let Some(node) = self.nodes.get(&id) else {
            return;
        };
        let (parent, name, is_dir) = (node.parent, node.name.clone(), node.is_dir());
        if let Some(dir) = self.nodes.get_mut(&parent)
            && dir.listed.remove(&id)
        {
            dir.children.remove(&name);
            dir.subdirectories -= u32::from(is_dir);
            let (below, unlisted) = self.counts(id);
            self.count(parent, -below, -unlisted);
        }
    }

    // ---- which directories are listed

    /// How many nodes are at and below node `id`, and how many directories of them are not
    /// listed.
    fn counts(&self, id: u64) -> (i32, i32) {
        let list = self.nodes.get(&id).and_then(|node| node.list.as_ref());
        let (below, unlisted) = list.map_or((0, 0), |list| (list.below, list.unlisted));
        (below.saturating_add(1), unlisted)
    }

    /// Adds to what directory `dir`, and each one that it is in, count below them.
    fn count(&mut self, mut dir: u64, below: i32, unlisted: i32) {
        while let Some(node) = self.nodes.get_mut(&dir) {
            if let Some(list) = &mut node.list {
                list.below += below;
                list.unlisted += unlisted;
            }
            if dir == ROOT {
                return;
            }
            dir = node.parent;
        }
    }

    /// Records that this server knows every entry of directory `id` as the store had them at that
    /// time and in that turn, or that it does not.
    pub(super) fn set_listed(&mut self, id: u64, at: Option<(Instant, u64)>) {
        let list = self.nodes.get_mut(&id).and_then(|dir| dir.list.as_mut());
        let Some(list) = list else { return };
        let was = list.at.is_some();
        list.at = at.map(|(at, _)| at);
        list.turn = at.map_or(0, |(_, turn)| turn);
        if was != at.is_some() {
            self.count(id, 0, if was { 1 } else { -1 });
        }
    }

    /// Removes node `id` and everything under it.
    pub(super) fn unlink(&mut self, id: u64) {
        self.detach(id);
        let mut left = vec![id];
        while let Some(id) = left.pop() {
            self.drop_blob(id);
            self.owing.remove(&id);
            self.unlogged.remove(&id);
            if let Some(node) = self.nodes.remove(&id) {
                left.extend(node.children.into_values());
                if node.logged {
                    self.logged -= 1;
                    self.left.push((node.parent, node.name));
                }
                if node.list.is_some() {
                    self.leave_absent(id);
                }
            }
        }
    }

    // ---- the log of the nodes

    /// The mode or the owner of node `id` changed.
    pub(super) fn relog(&mut self, id: u64) {
        if !self.has_object(id) {
            self.unlogged.insert(id);
        }
    }

    /// Whether an object keeps the mode, the owner and the times of node `id`.
    pub(super) fn has_object(&self, id: u64) -> bool {
        self.keeps && (id != ROOT || self.has_root)
    }

    /// What no server could tell of node `id` from the store alone.
    fn kept_of(&self, id: u64, node: &Node) -> Option<Kept> {
        let dir = node.is_dir();
        let mode = if dir { DIR_MODE } else { self.file_mode };
        let own = Own {
            mode: node.mode,
            uid: node.uid,
            gid: node.gid,
        };
        let is_usual = (own.mode, own.uid, own.gid) == (mode, 0, 0);
        let own = (!self.has_object(id) && !is_usual).then_some(own);
        let place = (node.parent, node.name.clone());
        let is_named = id == ROOT || id == id_of(place.0, &place.1);
        let is_handed = node.list.as_ref().is_some_and(|list| list.handed);
        let home = Some(node.home).filter(|home| *home != usual_home(id, &place));
        let kept = Kept { id, dir, home, own };
        (own.is_some() || !is_named || is_handed).then_some(kept)
    }

    /// Whether the log of the nodes has all it is to say.
    pub(super) fn is_logged(&self) -> bool {
        self.unlogged.is_empty() && self.left.is_empty()
    }

    /// The lines the log of the nodes lacks, in the order in which they hold.
    pub(super) fn node_lines(&mut self) -> Vec<(Place, Option<Kept>)> {
        let mut lines: Vec<_> = self.left.iter().map(|at| (at.clone(), None)).collect();
        for id in &self.unlogged {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            let line = self.kept_of(*id, node);
            let (was, is) = (node.logged, line.is_some());
            if was || is {
                lines.push(((node.parent, node.name.clone()), line));
            }
            self.logged = self.logged + usize::from(is) - usize::from(was);
            if let Some(node) = self.nodes.get_mut(id) {
                node.logged = is;
            }
        }
        lines
    }

    /// The log of the nodes says what [`State::node_lines`] answered.
    pub(super) fn node_lines_written(&mut self) {
        self.unlogged.clear();
        self.left.clear();
    }

    /// Every line of the log of the nodes.
    pub(super) fn all_node_lines(&self) -> Vec<(Place, Kept)> {
        let logged = self.nodes.iter().filter(|(_, node)| node.logged);
        logged
            .filter_map(|(id, node)| {
                let kept = self.kept_of(*id, node)?;
                Some(((node.parent, node.name.clone()), kept))
            })
            .chain(self.kept.iter().map(|(at, kept)| (at.clone(), *kept)))
            .collect()
    }

    /// The directory at `path` (`a/b`), made where missing; `None` where a file is in the way.
    pub(super) fn make_dirs(&mut self, path: &str, at: Time) -> Option<u64> {
        let mut at_id = ROOT;
        for segment in path.split('/').filter(|s| !s.is_empty()) {
            let existing = self.nodes.get(&at_id)?.children.get(segment).copied();
            at_id = match existing {
                Some(id) if self.nodes.get(&id)?.kind == Kind::Dir => id,
                Some(_) => return None,
                None => self.insert_dir(at_id, segment, at),
            };
        }
        Some(at_id)
    }

    /// Adds directory `name` of `parent`, which the store tells of by a key below it: whether it
    /// has a marker is not known.
    pub(super) fn insert_dir(&mut self, parent: u64, name: &str, at: Time) -> u64 {
        let id = self.insert(parent, name, Kind::Dir, at);
        let said = self.unread();
        if let Some(dir) = self.nodes.get_mut(&id) {
            dir.said = said;
        }
        id
    }

    /// Adds what a listing names. A key that a name of the tree cannot carry, or that has a file
    /// for a directory, is not served: `false`.
    pub(super) fn add_listed(&mut self, object: &StoredObject) -> bool {
        let is_root = object.key.is_empty() && self.has_root;
        if !is_root && !is_servable(&object.key) {
            return false;
        }
        let at = object.modified.map_or_else(Time::now, Time::of);
        let said = self.unread();
        if is_root || object.key.ends_with('/') {
            let Some(dir) = self.make_dirs(&object.key, at) else {
                return false;
            };
            if let Some(node) = self.nodes.get_mut(&dir) {
                node.stored = true;
                node.stored_at = Some(at);
                node.said = said;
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
            node.lies_in(object);
            node.said = said;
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
        if id != ROOT && self.nodes.get(&id)?.is_dir() {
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
        (!self.nodes.get(&id)?.is_dir()).then_some(id)
    }

    /// Has node `id`, which just took its key, stand for the object the store still holds under
    /// it: a delete that is owed turns into the write that replaces it.
    pub(super) fn take_key(&mut self, id: u64) {
        let Some(key) = self.key_of(id) else { return };
        if let Some(doomed) = self.deletes.remove(&key)
            && let Some(node) = self.nodes.get_mut(&id)
        {
            node.stored = !doomed.absent;
            node.etag = doomed.etag;
            node.stored_at = None;
            node.doubt = doomed.doubt;
            if doomed.after == Some(id) {
                // It came back to the key that holds its own bytes.
                node.moved = false;
            } else {
                node.after = doomed.after;
            }
            if let Some(base) = &mut node.base
                && base.key.as_deref() == Some(&key)
            {
                base.key = None;
            }
        }
        self.unsaved.insert(key);
    }

    /// Has node `id`, which is about to leave its key, give up the object the store holds under
    /// it. The object stays until the bytes in it are stored elsewhere: they are `by`'s where it
    /// keeps them under another key, and no one's where they are removed.
    pub(super) fn leave_key(&mut self, id: u64, by: Option<u64>) {
        let Some(key) = self.key_of(id) else { return };
        let marker = self.markers.remove(&key);
        if let Some(node) = self.nodes.get_mut(&id) {
            if node.is_dir() && !node.is_known() {
                // The marker of the old name says of the directory what this server did not read.
                let from = marker
                    .and_then(|marker| marker.from().map(str::to_owned))
                    .or_else(|| {
                        let is_there = node.stored;
                        is_there.then(|| key.clone())
                    });
                node.base = from.map(|from| Base {
                    key: Some(from.into()),
                    etag: None,
                    size: 0,
                    limit: 0,
                });
            }
            let doubt = std::mem::take(&mut node.doubt);
            let stored = std::mem::take(&mut node.stored);
            if stored || doubt {
                let etag = node.etag.take();
                let after = node.after.take().or(by);
                if after == Some(id) {
                    node.moved = true;
                }
                let doomed = Doomed {
                    etag,
                    after,
                    doubt,
                    absent: !stored,
                    retry: Retry::default(),
                };
                self.deletes.insert(key.clone(), doomed);
            }
            if let Some(base) = node.base.as_mut().filter(|base| base.key.is_none()) {
                base.key = Some(key.as_str().into());
            }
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
        // Of a directory that is too large to be listed for one name, it is not known that this was
        // the last entry. A marker too many does no harm: what the store's own says is read first.
        let emptied = |node: &Node| node.children.is_empty() && !node.stored;
        if dir != ROOT && self.nodes.get(&dir).is_some_and(emptied) {
            self.mark(dir);
        }
    }

    /// Has the store owed the marker of directory `id`, with its mode and owner as they are now.
    pub(super) fn mark(&mut self, id: u64) {
        // The marker of a directory that had the name before may wait to be deleted, and a pass
        // of the write-back stores the markers first: the new one would go.
        self.take_key(id);
        let Some(key) = self.key_of(id) else { return };
        self.generation += 1;
        let from = self.nodes.get_mut(&id).and_then(|dir| dir.base.take());
        let from = from.and_then(|from| from.key).map(String::from);
        self.markers.owe(&key, self.generation, from);
        self.unsaved.insert(key);
    }

    /// The directory to look at before the marker `key` is stored: its own, or one that had the
    /// name before it and of which only the object under `key` says what this server does not know.
    pub(super) fn unread_before(&self, key: &str) -> Option<u64> {
        let mut keys = std::iter::once(key).chain(self.markers.readers_of(key));
        keys.find_map(|key| {
            let id = self.find(key)?;
            self.nodes.get(&id).filter(|dir| !dir.is_known())?;
            Some(id)
        })
    }

    /// Removes directory `id` where nothing keeps it: no entry, no marker the store has or is
    /// owed. Answers the directory it was in.
    pub(super) fn remove_if_gone(&mut self, id: u64) -> Option<u64> {
        let node = self.nodes.get(&id).filter(|_| id != ROOT)?;
        if !node.is_listed() || !node.children.is_empty() || node.stored {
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

    /// Gives node `id` its place in the cache, with `held` bytes of it on the disk.
    pub(super) fn hold(&mut self, id: u64, cached: Cached, held: u64) {
        self.drop_blob(id);
        if let Some(node) = self.nodes.get_mut(&id) {
            node.cached = Some(cached);
        }
        self.set_held(id, held);
        self.used(id);
    }

    /// Gives node `id` a place in the cache where it has none: the store has all of it.
    pub(super) fn place_in_cache(&mut self, id: u64) {
        let blob = self.next_blob;
        if let Some(node) = self.nodes.get_mut(&id)
            && node.cached.is_none()
        {
            let part = match node.base {
                Some(_) => Part::Missing,
                None => Part::Own,
            };
            node.cached = Some(Cached::new(blob, self.grid, node.size, part));
            self.next_blob += 1;
            self.used(id);
        }
    }

    /// Counts `more` bytes of node `id` in the cache, which may have been there before: they are no
    /// more than the parts have that are there. What a file grew by is zeros, and takes no room.
    pub(super) fn add_held(&mut self, id: u64, more: u64) {
        let held = self.nodes.get(&id).and_then(|node| {
            let most = node.cached.as_ref()?.held(node.size);
            Some((node.held + more).min(most))
        });
        self.set_held(id, held.unwrap_or(0));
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

    /// Takes node `id`'s place in the cache from it; the files are removed once the journal names
    /// them no more.
    pub(super) fn drop_blob(&mut self, id: u64) {
        self.set_held(id, 0);
        if let Some(node) = self.nodes.get_mut(&id)
            && let Some(cached) = node.cached.take()
        {
            self.clean.remove(&node.used);
            if cached.made || cached.mapped {
                self.unlinked.push(cached.id);
            }
        }
    }

    /// Records a use of node `id`.
    pub(super) fn used(&mut self, id: u64) {
        self.tick += 1;
        if let Some(node) = self.nodes.get_mut(&id) {
            self.clean.remove(&node.used);
            node.used = self.tick;
            if node.cached.is_some() && node.owed == 0 && node.stored {
                self.clean.insert(self.tick, id);
            }
        }
    }

    /// The keys whose entry in the journal names node `id`'s place in the cache as one that goes
    /// first.
    pub(super) fn keys_after(&self, id: u64) -> Vec<String> {
        let deletes = self.deletes.iter();
        let deletes = deletes.filter(|(_, doomed)| doomed.after == Some(id));
        let waits = |other: &&u64| self.nodes.get(other).is_some_and(|n| n.after == Some(id));
        let waiting = self.owing.iter().filter(waits);
        deletes
            .map(|(key, _)| key.clone())
            .chain(waiting.filter_map(|id| self.key_of(*id)))
            .collect()
    }

    /// Has the store owed node `id`'s file as it is now.
    pub(super) fn owe(&mut self, id: u64, written: Option<Instant>) {
        self.place_in_cache(id);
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

    /// Takes node `id`'s place in the cache from it where the cache has nothing of it.
    pub(super) fn leave_if_empty(&mut self, id: u64) {
        let is_empty = self.nodes.get(&id).is_some_and(|node| {
            let bare = |cached: &Cached| !cached.made && cached.coming.is_empty();
            node.pins == 0 && node.base.is_some() && node.cached.as_ref().is_some_and(bare)
        });
        if is_empty {
            self.drop_blob(id);
        }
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
                etag: doomed.etag.as_deref().map(str::to_owned),
                after: self.awaited_blob(doomed.after),
                doubt: doomed.doubt,
                absent: doomed.absent,
            });
        }
        if let Some(marker) = self.markers.get(key) {
            let dir = self.find(key).and_then(|id| self.nodes.get(&id));
            return Some(Entry::Marker {
                from: marker.from().map(str::to_owned),
                stated: dir.map(Node::stated).unwrap_or_default(),
            });
        }
        self.upload_of(self.file_at(key)?)
    }

    fn upload_of(&self, id: u64) -> Option<Entry> {
        let node = self.nodes.get(&id).filter(|node| node.owed != 0)?;
        let cached = node.cached.as_ref()?;
        let is_partial = cached.mapped || !cached.made;
        let base = node.base.as_ref().filter(|_| is_partial);
        Some(Entry::Upload {
            blob: cached.id,
            from: base.map(|base| FromObject {
                key: base.key.as_deref().map(str::to_owned),
                etag: base.etag.as_deref().map(str::to_owned),
                size: base.size,
                limit: base.limit,
            }),
            replaces: node.stored,
            etag: node.etag.as_deref().map(str::to_owned),
            after: self.awaited_blob(node.after),
            moved: node.moved,
            stated: node.stated(),
        })
    }

    fn awaited_blob(&self, after: Option<u64>) -> Option<u64> {
        let node = self.nodes.get(&self.awaited(after)?)?;
        node.cached.as_ref().map(|cached| cached.id)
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

    /// Lays over the listed namespace, which has nothing that a journal says is to be deleted, what
    /// else that journal says the store is owed. `find` answers what
    /// the cache has of an upload, and how long the file is. Answers the keys whose cache file is
    /// gone.
    pub(super) fn adopt(
        &mut self,
        entries: &Entries,
        find: impl Fn(&Entry) -> Option<Found>,
    ) -> Vec<String> {
        let now = self.now();
        let mut lost = Vec::new();
        let mut by_blob = BTreeMap::new();
        for (key, entry) in entries {
            if let Entry::Marker { from, stated } = entry
                && let Some(id) = self.make_dirs(key, now)
            {
                self.markers.owe(key, 0, from.clone());
                self.restate(id, stated);
            }
        }
        for (key, entry) in entries {
            let Entry::Upload {
                blob,
                moved,
                from,
                stated,
                ..
            } = entry
            else {
                continue;
            };
            self.next_blob = self.next_blob.max(blob + 1);
            let Some(found) = find(entry) else {
                lost.push(key.clone());
                continue;
            };
            let (cached, size) = (found.cached, found.size);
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
                // The server before this one may have died with an upload on its way.
                node.doubt = true;
                node.mtime = found.written.unwrap_or(now);
                node.base = from.as_ref().map(|from| Base {
                    key: from.key.as_deref().map(Into::into),
                    etag: from.etag.as_deref().map(Into::into),
                    size: from.size,
                    limit: from.limit.min(size),
                });
            }
            self.restate(id, stated);
            let held = cached.held(size);
            self.hold(id, cached, held);
            self.owe(id, None);
            by_blob.insert(*blob, id);
        }
        let node_of = |after: &Option<u64>| after.and_then(|blob| by_blob.get(&blob).copied());
        for (key, entry) in entries {
            match entry {
                Entry::Delete {
                    etag,
                    after,
                    doubt,
                    absent,
                } => {
                    let doomed = Doomed {
                        etag: etag.as_deref().map(Into::into),
                        after: node_of(after),
                        doubt: *doubt,
                        absent: *absent,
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
                        node.etag = etag.as_deref().map(Into::into);
                        node.after = node_of(after);
                    }
                }
                Entry::Marker { .. } => {}
            }
        }
        lost
    }

    /// Gives node `id` what the journal says of it.
    fn restate(&mut self, id: u64, stated: &Stated) {
        let keeps = self.keeps;
        if let Some(node) = self.nodes.get_mut(&id) {
            node.take_stated(stated);
            let is_all = stated.mode.is_some() && stated.uid.is_some() && stated.gid.is_some();
            node.said = if is_all || !keeps {
                Said::Known
            } else {
                Said::Unread
            };
            if !keeps {
                node.set = Fields::default();
            }
        }
    }
}

/// What the cache has of a file that the journal names.
pub(super) struct Found {
    pub(super) cached: Cached,
    pub(super) size: u64,
    /// When its cache file was written last.
    pub(super) written: Option<Time>,
}

/// Whether a client gives `name` to a file that it removes while it holds it open.
pub(super) fn is_held_open(name: &str) -> bool {
    name.starts_with(HELD_OPEN)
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

/// Whether a store that lists `name` can say it: its listing is XML, which has no spelling for a
/// control character. Some stores refuse the key, and others answer a listing nobody can read.
pub(super) fn is_listable(name: &str) -> bool {
    !name
        .chars()
        .any(|c| matches!(c, '\0'..='\x1f' | '\x7f' | '\u{fffe}' | '\u{ffff}'))
}

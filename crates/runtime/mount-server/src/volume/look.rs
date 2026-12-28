//! What the store's objects say of their files beside the bytes: the kind, the mode, the owner and
//! the times ([`crate::stated`]). A listing has none of it, so the server reads the metadata of an
//! object at the file's first use, and once more where a listing shows that it was stored again.
//!
//! A look is a task of its own, as a fetch is. The answer that brings a small file's bytes brings
//! its metadata too, so a first use of one costs one request and not two. A client that goes
//! through a directory in the order of its listing has more entries looked at ahead of it each
//! time, and one that does in another order some beside each of its own. Where it reads them, the
//! looks bring the bytes of small files too.

use std::ops::Bound;
use std::time::Instant;

use tokio::sync::watch;

use super::cached::Cached;
use super::fetch::{Lack, Need, Source};
use super::listing::Want;
use super::state::{Fields, Node, Said, State};
use super::{Answer, Attributes, DIR_MODE, ROOT, Status, Time, Volume};
use crate::error::Result;
use crate::stated::Stated;
use crate::store::{Metadata, Store};

/// The largest file of which a first use fetches the bytes too.
const SMALL: u64 = 64 << 10;

/// The looks of a volume in flight that no call waits for yet.
pub(super) const LOOKS: usize = 64;

/// The entries that are looked at ahead of a client that goes through a directory in its order.
const AHEAD_FIRST: usize = 4;
const AHEAD_MOST: usize = 64;

/// The looks that wait or are in flight for a client that goes from directory to directory, at most:
/// while the first of them end, the next ones begin.
const LOOKS_AHEAD: usize = 2 * LOOKS;

/// A client that goes through one in another order, that of the names for example, has one more
/// entry looked at beside each of its own for this many of them, up to the most.
const OTHERS_FIRST: usize = 8;
const OTHERS_MOST: usize = 4;

/// The entries that are passed over in search of one to look at.
const OVER: usize = 256;

/// The directories in which a client's way is kept in mind.
const WALKS: usize = 64;

/// How often a call starts over where the file is renamed, or written elsewhere, meanwhile.
const TRIES: usize = 4;

/// A look on its way, and how it ended.
pub(super) type Looked = watch::Receiver<Option<Result<(), Lack>>>;

/// What a client does with the entries of a directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Way {
    Look,
    /// It reads them from their beginning.
    Read,
    /// It lists those that are directories.
    List,
}

/// How far a client is that goes through the entries of a directory.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Walk {
    /// The entry it asked for last.
    at: u64,
    /// The last entry that is looked at ahead of it in the order of the listing, and how many are
    /// at a time.
    edge: u64,
    width: usize,
    /// The entries that it asked for in another order, and how far the listing was looked at
    /// beside them.
    others: usize,
    swept: u64,
}

impl Walk {
    /// Whether entry `id` of directory `dir` is one of the next in the order of the listing.
    fn goes_on(&self, state: &State, dir: u64, id: u64) -> bool {
        let mut next = state.after(dir, self.at).take(AHEAD_FIRST);
        id > self.at && (id <= self.edge || next.any(|at| at == id))
    }

    /// The same for one that lists the directories of `dir` and passes the files over.
    fn lists_on(&self, state: &State, dir: u64, id: u64) -> bool {
        let next = state.after(dir, self.at).take(OVER);
        let mut next = next.filter(|at| state.is_dir(*at)).take(AHEAD_FIRST);
        id > self.at && (id <= self.edge || next.any(|at| at == id))
    }
}

/// How a look is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    /// A call waits for it.
    Asked,
    /// No call waits for it yet.
    Ahead,
    /// The same, and the bytes of the file come with it.
    Bytes,
}

/// The object that says of a node what this server does not know.
enum Teller {
    /// The one that has a file's bytes.
    Source(Source),
    /// The one under this key.
    Key(String),
}

/// A look in flight. The volume forgets it once this goes.
struct Look {
    volume: Volume,
    id: u64,
    end: watch::Sender<Option<Result<(), Lack>>>,
}

impl Drop for Look {
    fn drop(&mut self) {
        let mut state = self.volume.state.lock();
        let own = self.end.subscribe();
        let looked = state.looks.get(&self.id);
        if looked.is_some_and(|looked| looked.same_channel(&own)) {
            state.looks.remove(&self.id);
        }
    }
}

impl Look {
    async fn run(self, how: How) {
        let _place = match how {
            How::Asked => None,
            How::Ahead | How::Bytes => Some(self.volume.looking.acquire().await),
        };
        if how == How::Bytes {
            // Where that fails the look says why.
            let need = Need::Parts(0..1);
            let _ = self.volume.with(self.id, &need, |_| Ok(())).await;
        }
        let done = self.volume.look_now(self.id).await;
        // Whoever comes from now on looks anew.
        self.volume.state.lock().looks.remove(&self.id);
        self.end.send_replace(Some(done));
    }
}

impl State {
    /// The entries of directory `dir` after `id`, in the order of its listing.
    fn after(&self, dir: u64, id: u64) -> impl Iterator<Item = u64> + '_ {
        let listed = self.nodes.get(&dir).map(|dir| &dir.listed);
        let after = listed.map(|listed| listed.range((Bound::Excluded(id), Bound::Unbounded)));
        after.into_iter().flatten().copied()
    }

    /// Whether the store is left alone for a while: it answered nothing.
    fn is_away(&self) -> bool {
        self.away.is_some_and(|until| Instant::now() < until)
    }

    fn is_dir(&self, id: u64) -> bool {
        self.nodes.get(&id).is_some_and(Node::is_dir)
    }

    /// Adds to `next` the first entries of directory `dir` that are to be looked at; answers the
    /// last entry that it came to.
    fn unknown_of(&self, dir: u64, next: &mut Vec<u64>) -> u64 {
        let most = next.len() + AHEAD_MOST;
        let mut last = 0;
        for at in self.after(dir, 0).take(OVER) {
            if next.len() >= most {
                break;
            }
            last = at;
            let is_unknown = self.nodes.get(&at).is_some_and(|node| !node.is_known());
            if is_unknown && !self.looks.contains_key(&at) {
                next.push(at);
            }
        }
        last
    }

    fn keep_walk(&mut self, dir: u64, way: Way, walk: Walk) {
        if self.walks.len() >= WALKS && !self.walks.contains_key(&(dir, way)) {
            self.walks.retain(|(_, way), _| *way == Way::List);
            if self.walks.len() >= WALKS {
                self.walks.clear();
            }
        }
        self.walks.insert((dir, way), walk);
    }

    /// Which object says of node `id` what this server does not know.
    fn teller_of(&self, id: u64) -> Option<Teller> {
        let node = self.nodes.get(&id)?;
        let key = || self.key_of(id);
        if node.is_dir() {
            let marker = key().and_then(|key| self.markers.get(&key));
            let from = marker.and_then(|marker| marker.from.clone());
            // Whether one that is not listed has a marker is not known.
            return from
                .or_else(|| key().filter(|_| node.stored || !node.is_listed()))
                .map(Teller::Key);
        }
        match Source::of(self, id) {
            Some(source) => Some(Teller::Source(source)),
            None => key().filter(|_| node.stored).map(Teller::Key),
        }
    }

    /// Takes in what `metadata`, of the object that says it, say of node `id`.
    pub(super) fn learn(&mut self, id: u64, metadata: &Metadata, modified: Option<Time>) {
        let now = self.now();
        let (keeps, file_mode) = (self.keeps, self.file_mode);
        let key = self.key_of(id);
        let Some(node) = self.nodes.get_mut(&id).filter(|node| !node.is_known()) else {
            return;
        };
        if !keeps {
            node.said = Said::Known;
            return;
        }
        let mode = if node.is_dir() { DIR_MODE } else { file_mode };
        node.learn(&Stated::of(metadata), modified, mode, now);
        let mut is_owed = node.owed != 0;
        if let Some(key) = key {
            if let Some(marker) = self.markers.get_mut(&key).filter(|_| node.is_dir()) {
                marker.from = None;
                is_owed = true;
            }
            if is_owed {
                self.unsaved.insert(key);
            }
        }
    }
}

impl Volume {
    /// The node `name` in directory `dir`, and it is as its object says.
    pub async fn find(&self, dir: u64, name: &str) -> Answer<u64> {
        for _ in 0..TRIES {
            let id = match name {
                "." | ".." => self.lookup(dir, name)?,
                _ => self.know(dir, name).await?.ok_or(Status::NoEnt)?,
            };
            match self.asked(id).await {
                // It went while it was looked at.
                Err(Status::Stale) => {}
                looked => return looked.map(|_| id),
            }
        }
        Err(Status::Jukebox)
    }

    /// The attributes of `id`, for a client that asks for them.
    pub async fn asked(&self, id: u64) -> Answer<Attributes> {
        let late = {
            let mut state = self.state.lock();
            self.walk(&mut state, id, Way::Look);
            let node = state.nodes.get(&id).ok_or(Status::Stale)?;
            let answer = node.is_known().then(|| node.attributes(id));
            let dir = if node.is_dir() { id } else { node.parent };
            let away = state.away;
            let list = state.list_of(dir).ok_or(Status::Stale)?;
            list.asked = Some(Instant::now());
            let is_late = list.at.is_some_and(|at| !self.holds(at, away));
            match answer {
                Some(answer) if !is_late => return Ok(answer),
                _ => is_late.then_some(dir),
            }
        };
        if let Some(dir) = late {
            self.list(dir, Want::Name).await?;
        }
        self.look(id).await.map_err(|lack| lack.status)?;
        self.attributes(id)
    }

    /// Has this server know of node `id` what its object says.
    pub(super) async fn look(&self, id: u64) -> Result<(), Lack> {
        let mut is_fetched = false;
        for _ in 0..TRIES {
            let mut looked = {
                let mut state = self.state.lock();
                let node = state.nodes.get(&id).ok_or(Status::Stale)?;
                if node.is_known() {
                    return Ok(());
                }
                let is_small = !is_fetched && self.is_small(&state, id);
                (!is_small).then(|| self.start_look(&mut state, id, How::Asked))
            };
            let Some(looked) = &mut looked else {
                is_fetched = true;
                // Where that fails the look says why.
                let _ = self.with(id, &Need::Parts(0..1), |_| Ok(())).await;
                continue;
            };
            let end = looked.wait_for(Option::is_some).await;
            if let Ok(Some(Err(lack))) = end.map(|end| *end) {
                return Err(lack);
            }
        }
        Err(Status::Jukebox.into())
    }

    /// Whether a first use of file `id` fetches its bytes: they are few, and the cache has room.
    fn is_small(&self, state: &State, id: u64) -> bool {
        let has_room = |node: &Node| state.cached + node.size <= self.cache_max;
        state.nodes.get(&id).is_some_and(has_room)
            && self.is_few(state, id)
            && !state.looks.contains_key(&id)
            && !self.disk_was_full()
    }

    /// Whether the cache lacks the bytes of file `id`, and they are few.
    fn is_few(&self, state: &State, id: u64) -> bool {
        state.nodes.get(&id).is_some_and(|node| {
            let lacks = |cached: &Cached| !cached.is_whole();
            node.base.is_some()
                && (1..=SMALL.min(self.sizes.part)).contains(&node.size)
                && node.cached.as_ref().is_none_or(lacks)
        })
    }

    fn start_look(&self, state: &mut State, id: u64, how: How) -> Looked {
        if let Some(looked) = state.looks.get(&id) {
            return looked.clone();
        }
        let (end, looked) = watch::channel(None);
        state.looks.insert(id, looked.clone());
        let look = Look {
            volume: self.clone(),
            id,
            end,
        };
        tokio::spawn(look.run(how));
        looked
    }

    async fn look_now(&self, id: u64) -> Result<(), Lack> {
        let store = self.store();
        for _ in 0..TRIES {
            let teller = {
                let mut state = self.state.lock();
                let node = state.nodes.get(&id).ok_or(Status::Stale)?;
                if node.is_known() {
                    return Ok(());
                }
                let Some(teller) = state.teller_of(id) else {
                    // No object says anything of it.
                    if let Some(node) = state.nodes.get_mut(&id) {
                        node.said = Said::Known;
                    }
                    return Ok(());
                };
                teller
            };
            let looked = match &teller {
                Teller::Source(source) => self.look_again(&store, source).await,
                Teller::Key(key) => self.look_at(&store, id, key).await,
            };
            looked.map_err(|error| {
                tracing::warn!(session = %self.session, error = %error.chain(), "a look at an object failed");
                Lack::of(&error)
            })?;
        }
        Ok(())
    }

    /// Looks at the object under `key`, which has no byte of node `id` that the cache lacks.
    async fn look_at(&self, store: &Store, id: u64, key: &str) -> Result<()> {
        let found = store.head(key).await?;
        let mut state = self.state.lock();
        if !matches!(state.teller_of(id), Some(Teller::Key(now)) if now == key) {
            return Ok(());
        }
        let (object, metadata) = found.unzip();
        let is_marker = object.is_some() && state.key_of(id).as_deref() == Some(key);
        let modified = object.and_then(|object| object.modified).map(Time::of);
        if let Some(node) = state.nodes.get_mut(&id).filter(|_| is_marker) {
            node.stored = true;
            node.stored_at = modified;
        }
        state.learn(id, &metadata.unwrap_or_default(), modified);
        self.record(&mut state)
    }

    /// Records that a client looks at entry `id`, or reads it: one that goes through the directory
    /// has the next ones looked at. Where it reads each of them, their bytes come too.
    pub(super) fn walk(&self, state: &mut State, id: u64, way: Way) {
        let Some(node) = state.nodes.get(&id).filter(|_| id != ROOT) else {
            return;
        };
        if state.is_away() {
            return;
        }
        let (dir, is_known) = (node.parent, node.is_known());
        let before = state.walks.get(&(dir, way)).copied();
        if before.is_some_and(|walk| walk.at == id) {
            return;
        }
        let goes_on = before.filter(|walk| walk.goes_on(state, dir, id));
        if goes_on.is_none() && is_known && way == Way::Look {
            return;
        }
        let mut walk = before.unwrap_or_default();
        // The entries to look at, from which on, and how many are passed over at most for them.
        let (from, most, over) = if goes_on.is_some() {
            let after = state.after(dir, id);
            let ahead = after.take_while(|at| *at <= walk.edge).count();
            if ahead > walk.width / 2 {
                (id, 0, 0)
            } else {
                walk.width = (walk.width * 2).clamp(AHEAD_FIRST, AHEAD_MOST);
                (id, walk.width, walk.width)
            }
        } else {
            walk.edge = id;
            walk.width = 0;
            walk.others += 1;
            let most = (walk.others / OTHERS_FIRST).min(OTHERS_MOST);
            (walk.swept, most, OVER)
        };
        // It reads what it looks at.
        let reads = state.walks.get(&(dir, Way::Read));
        let has_read = way == Way::Read || reads.is_some_and(|read| read.at == walk.at);
        walk.at = id;
        let mut next = Vec::new();
        let mut last = from;
        for at in state.after(dir, from).take(over) {
            if next.len() == most {
                break;
            }
            last = at;
            let bytes = has_read && self.brings_bytes(state, at);
            if bytes || state.nodes.get(&at).is_some_and(|node| !node.is_known()) {
                next.push((at, bytes));
            }
        }
        if goes_on.is_some() {
            walk.edge = walk.edge.max(last);
        } else if most > 0 {
            walk.swept = last;
        }
        state.keep_walk(dir, way, walk);
        for (at, bytes) in next {
            let how = if bytes { How::Bytes } else { How::Ahead };
            self.start_look(state, at, how);
        }
    }

    /// Records that a client lists directory `dir` with what its entries are. The listing of the
    /// store does not say it of every one, and most programs that go through a tree ask for it: so
    /// the first entries are looked at, and those of the directories that such a program comes to
    /// next.
    pub(crate) fn lists(&self, dir: u64) {
        let mut state = self.state.lock();
        let state = &mut *state;
        if state.is_away() {
            return;
        }
        let mut next = Vec::new();
        let last = state.unknown_of(dir, &mut next);
        if state.after(dir, last).next().is_some() {
            let before = state.walks.get(&(dir, Way::Look)).copied();
            let walk = Walk {
                at: 0,
                edge: last,
                width: AHEAD_MOST,
                ..before.unwrap_or_default()
            };
            state.keep_walk(dir, Way::Look, walk);
        }
        let parent = state.nodes.get(&dir).map(|node| node.parent);
        if let Some(parent) = parent.filter(|_| dir != ROOT) {
            self.lists_beside(state, parent, dir, &mut next);
        }
        for id in next {
            self.start_look(state, id, How::Ahead);
        }
    }

    /// Adds to `next` what is to be looked at in the directories of `parent` after `dir`, where the
    /// client lists one after the other.
    fn lists_beside(&self, state: &mut State, parent: u64, dir: u64, next: &mut Vec<u64>) {
        let before = state.walks.get(&(parent, Way::List)).copied();
        if before.is_some_and(|walk| walk.at == dir) {
            return;
        }
        let goes_on = before.filter(|walk| walk.lists_on(state, parent, dir));
        let mut walk = goes_on.unwrap_or_default();
        walk.at = dir;
        walk.edge = walk.edge.max(dir);
        if goes_on.is_some() {
            walk.width = (walk.width * 2).clamp(2 * AHEAD_FIRST, LOOKS_AHEAD);
            let most = walk.width.saturating_sub(state.looks.len());
            for at in state.after(parent, walk.edge).take(OVER) {
                if state.is_dir(at) {
                    let is_listed = state.nodes.get(&at).is_some_and(Node::is_listed);
                    // One that is not listed yet is come to again.
                    if !is_listed || next.len() >= most {
                        break;
                    }
                    state.unknown_of(at, next);
                }
                walk.edge = at;
            }
        }
        state.keep_walk(parent, Way::List, walk);
    }

    /// Whether the bytes of file `id` are fetched ahead of a client that reads the files of its
    /// directory: they are few, the cache lacks them, and it is large enough to keep all that is
    /// fetched so.
    fn brings_bytes(&self, state: &State, id: u64) -> bool {
        let small = SMALL.min(self.sizes.part);
        self.cache_max >= 4 * AHEAD_MOST as u64 * small
            && self.is_few(state, id)
            && !self.disk_was_full()
    }

    /// Has the store owed the mode, the owner and the times of node `id`, of which a client set
    /// `fields`.
    pub(super) fn owe_stated(&self, state: &mut State, id: u64, fields: Fields) {
        if !state.has_object(id) {
            return state.relog(id);
        }
        let Some(node) = state.nodes.get_mut(&id) else {
            return;
        };
        node.set.add(fields);
        if node.is_dir() {
            state.mark(id);
        } else {
            state.owe(id, Some(Instant::now()));
            state.unsaved.extend(state.key_of(id));
        }
    }
}

#[cfg(test)]
#[path = "look.test.rs"]
mod tests;

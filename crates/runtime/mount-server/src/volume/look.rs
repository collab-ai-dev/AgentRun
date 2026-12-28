//! What the store's objects say of their files beside the bytes: the kind, the mode, the owner and
//! the times ([`crate::stated`]). A listing has none of it, so the server reads the metadata of an
//! object at the file's first use, and once more where a listing shows that it was stored again.
//!
//! A look is a task of its own, as a fetch is. The answer that brings a small file's bytes brings
//! its metadata too, so a first use of one costs one request and not two. A client that goes
//! through a directory in the order of its listing has more entries looked at ahead of it each
//! time.

use std::ops::Bound;
use std::time::Instant;

use tokio::sync::watch;

use super::cached::Cached;
use super::fetch::{Lack, Need, Source};
use super::listing::Want;
use super::state::{Fields, Said, State};
use super::{Answer, Attributes, DIR_MODE, ROOT, Status, Time, Volume};
use crate::error::Result;
use crate::stated::Stated;
use crate::store::{Metadata, Store};

/// The largest file of which a first use fetches the bytes too.
const SMALL: u64 = 64 << 10;

/// The looks of a volume in flight that no call waits for yet.
pub(super) const LOOKS: usize = 32;

/// The entries that are looked at ahead of a client that goes through a directory.
const AHEAD_FIRST: usize = 4;
const AHEAD_MOST: usize = 64;

/// The directories in which a client's way is kept in mind.
const WALKS: usize = 64;

/// How often a call starts over where the file is renamed, or written elsewhere, meanwhile.
const TRIES: usize = 4;

/// A look on its way, and how it ended.
pub(super) type Looked = watch::Receiver<Option<Result<(), Lack>>>;

/// How far a client is that looks at the entries of a directory in the order of its listing.
#[derive(Clone, Copy, Debug)]
pub(super) struct Walk {
    /// The entry it asked for last.
    at: u64,
    /// The last entry that is looked at ahead of it, and how many are at a time.
    edge: u64,
    width: usize,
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
    async fn run(self, is_ahead: bool) {
        let _place = if is_ahead {
            Some(self.volume.looking.acquire().await)
        } else {
            None
        };
        let done = self.volume.look_now(self.id).await;
        // Whoever comes from now on looks anew.
        self.volume.state.lock().looks.remove(&self.id);
        self.end.send_replace(Some(done));
    }
}

impl State {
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
            self.walk(&mut state, id);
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
                (!is_small).then(|| self.start_look(&mut state, id, false))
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
        state.nodes.get(&id).is_some_and(|node| {
            let lacks = |cached: &Cached| !cached.is_whole();
            node.base.is_some()
                && (1..=SMALL.min(self.sizes.part)).contains(&node.size)
                && node.cached.as_ref().is_none_or(lacks)
                && state.cached + node.size <= self.cache_max
                && !state.looks.contains_key(&id)
                && !self.disk_was_full()
        })
    }

    fn start_look(&self, state: &mut State, id: u64, is_ahead: bool) -> Looked {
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
        tokio::spawn(look.run(is_ahead));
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

    /// Records that a client asks for entry `id`: one that goes through the directory in its order
    /// has the next ones looked at.
    fn walk(&self, state: &mut State, id: u64) {
        let Some(node) = state.nodes.get(&id).filter(|_| id != ROOT) else {
            return;
        };
        let (dir, is_known) = (node.parent, node.is_known());
        let Some(listed) = state.nodes.get(&dir).map(|dir| &dir.listed) else {
            return;
        };
        let after = |id: u64| listed.range((Bound::Excluded(id), Bound::Unbounded));
        let walk = state.walks.get(&dir).copied();
        let goes_on = |walk: &Walk| {
            id > walk.at
                && (id <= walk.edge || after(walk.at).take(AHEAD_FIRST).any(|at| *at == id))
        };
        let next = match walk {
            Some(walk) if walk.at == id => return,
            Some(walk) if goes_on(&walk) => {
                let ahead = after(id).take_while(|at| **at <= walk.edge).count();
                let mut next = Walk { at: id, ..walk };
                let is_short = ahead <= walk.width / 2;
                if is_short {
                    next.width = (walk.width * 2).clamp(AHEAD_FIRST, AHEAD_MOST);
                }
                (next, is_short)
            }
            _ if is_known => return,
            _ => {
                let start = Walk {
                    at: id,
                    edge: id,
                    width: 0,
                };
                (start, false)
            }
        };
        let (mut walk, looks_on) = next;
        let mut unread = Vec::new();
        if looks_on {
            for at in after(id).take(walk.width) {
                walk.edge = walk.edge.max(*at);
                if state.nodes.get(at).is_some_and(|node| !node.is_known()) {
                    unread.push(*at);
                }
            }
        }
        if state.walks.len() >= WALKS && !state.walks.contains_key(&dir) {
            state.walks.clear();
        }
        state.walks.insert(dir, walk);
        for id in unread {
            self.start_look(state, id, true);
        }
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

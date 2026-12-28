//! What the cache fetches of the store's objects: the parts a call lacks, and more of them ahead
//! of a client that reads on and on.
//!
//! A fetch is a task of its own, so what one call waits for serves every other, and goes on where
//! the call is given up. It gathers one part at a time and lays it into the cache file only where
//! the file still lacks it.
//!
//! Every read names the version of the object that the file is of. Where the store has another
//! one by now, a file that nobody wrote here becomes that version, whole: the cache drops the
//! parts of the old one. A file with writes of its own keeps them, over the other version.

use std::fs;
use std::ops::{ControlFlow, Range};
use std::os::unix::fs::FileExt;
use std::time::Duration;

use snafu::ResultExt;
use tokio::sync::watch;

use super::cached::{AHEAD_MOST, Base, Cached, Coming, Part};
use super::look::Way;
use super::state::{Node, State};
use super::{Answer, Kind, Status, Time, Volume, io_status, status_of};
use crate::error::{FileSnafu, LackingSnafu, MountServerError, Result};
use crate::protocol::Fault;
use crate::store::{Metadata, Store, StoredObject};

/// The most parts of one request.
const REQUEST_PARTS: usize = 16;

/// The requests of one file in flight, beside those that a call waits for.
const FETCHES: usize = 4;

/// How often a call starts over where another writer keeps replacing the object.
const TRIES: usize = 4;

/// How long a fetch waits for an upload of its file before it looks again.
const UPLOAD_LOOK: Duration = Duration::from_millis(200);

/// What a call needs in the cache.
#[derive(Clone, Debug)]
pub(super) enum Need {
    /// These bytes, and more after them where the calls follow each other.
    Read { offset: u64, length: u64 },
    /// What a write of these bytes leaves of the parts they are in.
    Write { offset: u64, end: u64 },
    /// These parts.
    Parts(Range<usize>),
}

/// How far a fetch is. One that ends without a failure may leave parts out: they are asked for
/// again.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Progress {
    /// The first of its parts that did not come yet.
    next: usize,
    failed: Option<Lack>,
}

/// Why the cache does not have what a call needs.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lack {
    pub(super) status: Status,
    fault: Fault,
}

impl From<Status> for Lack {
    fn from(status: Status) -> Lack {
        Lack {
            status,
            fault: Fault::Host,
        }
    }
}

impl Lack {
    pub(super) fn of(error: &MountServerError) -> Lack {
        Lack {
            status: status_of(error),
            fault: error.fault(),
        }
    }

    pub(super) fn error(self, key: &str) -> MountServerError {
        LackingSnafu {
            key,
            fault: self.fault,
        }
        .build()
    }
}

/// A read of a file that the cache holds.
pub(crate) struct Reading {
    /// The cache file; a file without one is zeros.
    file: Option<fs::File>,
    offset: u64,
    /// How many bytes it reads.
    pub(crate) length: u32,
    /// Whether the file ends with them.
    pub(crate) eof: bool,
}

impl Reading {
    /// Fills `data`, of its length. The cache file holds zeros past what was written to it, as
    /// `data` does.
    pub(crate) fn fill(&self, data: &mut [u8]) -> Answer<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let mut done = 0usize;
        while done < data.len() {
            let at = self.offset + done as u64;
            match file.read_at(&mut data[done..], at) {
                Ok(0) => break,
                Ok(n) => done += n,
                Err(error) => return Err(io_status(&error)),
            }
        }
        Ok(())
    }
}

/// A file that stays in the cache while a call waits for parts of it.
struct Pinned<'a> {
    volume: &'a Volume,
    id: u64,
}

impl Drop for Pinned<'_> {
    fn drop(&mut self) {
        let mut state = self.volume.state.lock();
        if let Some(node) = state.nodes.get_mut(&self.id) {
            node.pins -= 1;
        }
        // A file that is larger than the cache leaves it between the calls of its reader.
        self.volume.evict(&mut state, self.volume.cache_max);
    }
}

/// A place in the cache, and the version of the object that has its bytes.
#[derive(Clone, Debug)]
pub(super) struct Source {
    id: u64,
    /// Its place in the cache, where it has one, and how often its base was replaced there.
    place: Option<(u64, u32)>,
    pub(super) key: String,
    pub(super) base: Base,
}

impl Source {
    /// Where the parts come from that the cache lacks of file `id`.
    pub(super) fn of(state: &State, id: u64) -> Option<Source> {
        let node = state.nodes.get(&id)?;
        let base = node.base.clone()?;
        let key = match &base.key {
            Some(key) => key.to_string(),
            None => state.key_of(id)?,
        };
        Some(Source {
            id,
            place: node.cached.as_ref().map(|cached| (cached.id, cached.epoch)),
            key,
            base,
        })
    }

    /// Whether the file's parts still come from here.
    fn holds(&self, state: &State) -> bool {
        Source::of(state, self.id).is_some_and(|now| {
            now.place == self.place && now.key == self.key && now.base.etag == self.base.etag
        })
    }
}

/// A fetch in flight. The file's place in the cache forgets it once this goes.
struct Fetch {
    volume: Volume,
    id: u64,
    blob: u64,
    epoch: u32,
    parts: Range<usize>,
    progress: watch::Sender<Progress>,
}

impl Drop for Fetch {
    fn drop(&mut self) {
        let mut state = self.volume.state.lock();
        if let Some(cached) = self.place(&mut state) {
            let own = self.progress.subscribe();
            cached
                .coming
                .retain(|coming| !coming.progress.same_channel(&own));
        }
    }
}

impl Fetch {
    /// The file's place in the cache, where it is the one this fetch is for.
    fn place<'a>(&self, state: &'a mut State) -> Option<&'a mut Cached> {
        let cached = state.nodes.get_mut(&self.id)?.cached.as_mut()?;
        ((cached.id, cached.epoch) == (self.blob, self.epoch)).then_some(cached)
    }

    async fn run(self) {
        let source = Source::of(&self.volume.state.lock(), self.id);
        let place = Some((self.blob, self.epoch));
        let Some(source) = source.filter(|source| source.place == place) else {
            return;
        };
        if let Err(error) = self.bring(&source).await {
            tracing::warn!(session = %self.volume.session, key = %source.key, error = %error.chain(), "a fetch from the store failed");
            let lack = Lack::of(&error);
            self.progress.send_modify(|at| at.failed = Some(lack));
        }
    }

    async fn bring(&self, source: &Source) -> Result<()> {
        let grid = self.volume.sizes.grid();
        let (start, end) = (grid.start(self.parts.start), grid.start(self.parts.end));
        let end = end.min(source.base.limit);
        if start >= end {
            return Ok(());
        }
        let mut at = self.parts.start;
        let whole = |at: usize| grid.length(at, end);
        let mut part = Vec::with_capacity(whole(at));
        let store = self.volume.store();
        let etag = source.base.etag.as_deref();
        let tell = |metadata: &Metadata| {
            let mut state = self.volume.state.lock();
            if self.place(&mut state).is_some() {
                let modified = state.nodes.get(&self.id).and_then(|node| node.stored_at);
                state.learn(self.id, metadata, modified);
                let _ = self.volume.save(&mut state);
            }
        };
        let range = (start, end - start);
        let read = store.read(&source.key, etag, range, tell, |mut frame| {
            while !frame.is_empty() {
                let most = whole(at) - part.len();
                let (now, rest) = frame.split_at(most.min(frame.len()));
                part.extend_from_slice(now);
                frame = rest;
                if part.len() == whole(at) {
                    if !self.lay(at, &part)? {
                        return Ok(ControlFlow::Break(()));
                    }
                    part.clear();
                    at += 1;
                    self.progress.send_modify(|progress| progress.next = at);
                }
            }
            Ok(ControlFlow::Continue(()))
        });
        if !read.await? {
            self.volume.look_again(&store, source).await?;
        }
        Ok(())
    }

    /// Lays part `at` into the cache file where the file still lacks it; `false` where the fetch
    /// is for nothing by now.
    fn lay(&self, at: usize, bytes: &[u8]) -> Result<bool> {
        let volume = &self.volume;
        let mut state = volume.state.lock();
        let Some(cached) = self.place(&mut state) else {
            return Ok(false);
        };
        let (part, stale) = (cached.part(at), cached.stale);
        let Some(node) = state
            .nodes
            .get_mut(&self.id)
            .filter(|_| part == Some(Part::Missing))
        else {
            return Ok(true);
        };
        let grid = volume.sizes.grid();
        let start = grid.start(at);
        let length = grid.length(at, node.size);
        // The file was cut while the bytes were on their way.
        let limit = node.base.as_ref().map_or(0, |base| base.limit);
        let bytes = &bytes[..grid.length(at, limit).min(bytes.len())];
        let file = volume.blob_file(node)?;
        let laid = file.write_all_at(bytes, start).and_then(|()| {
            let rest = start + bytes.len() as u64..start + length as u64;
            if stale { zero(&file, rest) } else { Ok(()) }
        });
        laid.context(FileSnafu {
            what: "write",
            path: volume.blob_path(self.blob),
        })?;
        if let Some(cached) = &mut node.cached {
            cached.set(at..at + 1, Part::Held);
            volume.map_parts(cached, at..at + 1)?;
        }
        state.add_held(self.id, length as u64);
        volume.evict(&mut state, volume.cache_max);
        Ok(true)
    }
}

fn zero(file: &fs::File, bytes: Range<u64>) -> std::io::Result<()> {
    let zeros = [0u8; 64 << 10];
    let mut at = bytes.start;
    while at < bytes.end {
        let most = usize::try_from(bytes.end - at).unwrap_or(usize::MAX);
        let now = &zeros[..zeros.len().min(most)];
        file.write_all_at(now, at)?;
        at += now.len() as u64;
    }
    Ok(())
}

impl Volume {
    /// Up to `count` bytes of file `id` at `offset`, and whether they end the file.
    pub(crate) async fn reading(&self, id: u64, offset: u64, count: u32) -> Answer<Reading> {
        let need = Need::Read {
            offset,
            length: u64::from(count),
        };
        let read = self.with(id, &need, |state| {
            if offset == 0 {
                self.walk(state, id, Way::Read);
            }
            state.used(id);
            let node = state.nodes.get_mut(&id).ok_or(Status::Stale)?;
            node.atime = Time::now();
            let left = node.size.saturating_sub(offset);
            let length = u32::try_from(left).map_or(count, |left| left.min(count));
            Ok(Reading {
                file: self.open_blob(node).map_err(|e| io_status(&e))?,
                offset,
                length,
                eof: u64::from(length) == left,
            })
        });
        read.await.map_err(|lack| lack.status)
    }

    /// The cache file of `node`, to read.
    pub(super) fn open_blob(&self, node: &Node) -> std::io::Result<Option<fs::File>> {
        let made = node.cached.as_ref().filter(|cached| cached.made);
        made.map(|cached| fs::File::open(self.blob_path(cached.id)))
            .transpose()
    }

    /// Runs `then` once the cache has what `need` says of file `id`, with nothing changed between.
    pub(super) async fn with<T>(
        &self,
        id: u64,
        need: &Need,
        then: impl FnOnce(&mut State) -> Answer<T>,
    ) -> Result<T, Lack> {
        let mut pinned: Option<Pinned<'_>> = None;
        let mut over = 0;
        loop {
            // What an upload needs is what makes room.
            let waits_for_room = pinned.is_none() && !matches!(need, Need::Parts(_));
            let coming = {
                let mut state = self.state.lock();
                if state.nodes.get(&id).ok_or(Status::Stale)?.kind == Kind::Dir {
                    return Err(Status::IsDir.into());
                }
                state.place_in_cache(id);
                let node = state.nodes.get_mut(&id).ok_or(Status::Stale)?;
                let part = lacks(node, need);
                if part.is_some() && pinned.is_none() {
                    node.pins += 1;
                    pinned = Some(Pinned { volume: self, id });
                }
                if part.is_none() || !waits_for_room {
                    self.fetch_ahead(id, node, need);
                }
                let Some(part) = part else {
                    return Ok(then(&mut state)?);
                };
                let coming = node.cached.iter().flat_map(|cached| &cached.coming);
                let mut coming = coming.filter(|coming| coming.parts.contains(&part));
                coming.next().map(|coming| (part, coming.progress.clone()))
            };
            if waits_for_room {
                self.room(false).await?;
                continue;
            }
            let (part, mut progress) = coming.ok_or(Status::Io)?;
            let came = progress.wait_for(|at| at.next > part || at.failed.is_some());
            match came.await.map(|at| *at) {
                Ok(at) if at.next > part => {}
                Ok(Progress {
                    failed: Some(lack), ..
                }) => return Err(lack),
                // It ended without the part.
                _ => {
                    over += 1;
                    if over >= TRIES {
                        return Err(Status::Jukebox.into());
                    }
                }
            }
        }
    }

    /// Starts the fetches that `need` asks for and that are not on their way: the one of the
    /// first part that lacks at once, and of the others as many as are in flight together.
    fn fetch_ahead(&self, id: u64, node: &mut Node, need: &Need) {
        let first = lacks(node, need);
        let Some(cached) = node.cached.as_mut().filter(|_| node.base.is_some()) else {
            return;
        };
        let (from, until) = match need {
            Need::Read { offset, length } => {
                let parts = cached.grid.over(*offset, *length);
                let most =
                    usize::try_from(self.cache_max / self.sizes.part / 8).unwrap_or(AHEAD_MOST);
                (parts.start, cached.ahead(&parts, most.min(AHEAD_MOST)))
            }
            Need::Write { .. } => match first {
                Some(part) => (part, part + 1),
                None => return,
            },
            Need::Parts(parts) => (parts.start, parts.end),
        };
        let worth = cached.worth();
        let mut at = from;
        while let Some(absent) = cached.first_absent(at..until) {
            let waited = first.is_some_and(|part| absent.contains(&part));
            let more_later = absent.end == until && until < cached.count();
            let small = matches!(need, Need::Read { .. }) && more_later && absent.len() < worth;
            if !waited && (small || cached.coming.len() >= FETCHES || self.disk_was_full()) {
                break;
            }
            let start = first.filter(|_| waited).unwrap_or(absent.start);
            let parts = start..absent.end.min(start + REQUEST_PARTS);
            at = parts.end;
            let (sender, progress) = watch::channel(Progress {
                next: parts.start,
                failed: None,
            });
            cached.coming.push(Coming {
                parts: parts.clone(),
                progress,
            });
            let fetch = Fetch {
                volume: self.clone(),
                id,
                blob: cached.id,
                epoch: cached.epoch,
                parts,
                progress: sender,
            };
            tokio::spawn(fetch.run());
        }
    }

    /// Looks what `source` is by now, of which the store says that it changed.
    pub(super) async fn look_again(&self, store: &Store, source: &Source) -> Result<()> {
        loop {
            let landed = self.progress.notified();
            let mut landed = std::pin::pin!(landed);
            landed.as_mut().enable();
            {
                let state = self.state.lock();
                if !source.holds(&state) {
                    return Ok(());
                }
                // It may be the upload of the file itself that landed.
                if !state.nodes.get(&source.id).is_some_and(|n| n.landing) {
                    break;
                }
            }
            let _ = tokio::time::timeout(UPLOAD_LOOK, landed).await;
        }
        let found = store.head(&source.key).await?;
        let landing = |state: &State| state.nodes.get(&source.id).is_some_and(|n| n.landing);
        if landing(&self.state.lock()) {
            return Ok(());
        }
        self.looked_again(source, found)
    }

    /// Takes in that the object of `source` is `found` by now, where the file is still of it.
    pub(super) fn looked_again(
        &self,
        source: &Source,
        found: Option<(StoredObject, Metadata)>,
    ) -> Result<()> {
        let mut state = self.state.lock();
        if !source.holds(&state) {
            return Ok(());
        }
        let metadata = found.as_ref().map(|(_, metadata)| metadata.clone());
        self.take_version(&mut state, source, found)?;
        // The listing says when the object was stored, and to the same precision each time.
        let modified = state.nodes.get(&source.id).and_then(|node| node.stored_at);
        state.learn(source.id, &metadata.unwrap_or_default(), modified);
        self.record(&mut state)
    }

    /// Takes in that the object of `source` is `found` by now.
    fn take_version(
        &self,
        state: &mut State,
        source: &Source,
        found: Option<(StoredObject, Metadata)>,
    ) -> Result<()> {
        let (id, now, keeps) = (source.id, state.now(), state.keeps);
        let from = source.base.key.as_deref();
        let Some(node) = state.nodes.get_mut(&id) else {
            return Ok(());
        };
        let doomed = from.and_then(|key| state.deletes.get_mut(key));
        let doubted = doomed.as_ref().map_or(node.doubt, |doomed| doomed.doubt);
        let is_owed = node.owed != 0;
        let is_same = |object: &StoredObject| {
            object.etag == source.base.etag
                && (object.etag.is_some() || object.size == source.base.size)
        };
        match &found {
            Some((object, _)) if is_same(object) => {}
            // An upload of this server that had no answer landed after all.
            Some((object, metadata)) if doubted && self.is_own(metadata) => {
                if let Some(base) = &mut node.base {
                    base.etag.clone_from(&object.etag);
                    base.size = object.size;
                    base.limit = base.limit.min(object.size);
                }
                match doomed {
                    Some(doomed) => {
                        doomed.etag.clone_from(&object.etag);
                        doomed.absent = false;
                    }
                    None => {
                        node.stored = true;
                        node.etag.clone_from(&object.etag);
                    }
                }
                state.unsaved.insert(source.key.clone());
                state.unsaved.extend(state.key_of(id));
            }
            Some((object, _)) if node.is_untouched() => {
                let under = (node.stored, node.etag.take(), node.stored_at);
                node.shows(object, now);
                if keeps {
                    node.is_old();
                }
                if let Some(base) = node.base.as_mut().filter(|_| from.is_some()) {
                    // It lies under the key that the file was renamed from.
                    base.key = from.map(Into::into);
                    (node.stored, node.etag, node.stored_at) = under;
                }
                if let Some(doomed) = doomed {
                    doomed.etag.clone_from(&object.etag);
                }
                let is_amended = !node.set.is_empty();
                state.drop_blob(id);
                if is_owed && from.is_none() && !is_amended {
                    state.settle(id);
                } else if is_owed {
                    state.owe(id, None);
                    state.unsaved.extend(state.keys_after(id));
                }
                state.unsaved.insert(source.key.clone());
                state.unsaved.extend(state.key_of(id));
            }
            None if node.is_untouched() => {
                let parent = node.parent;
                if is_owed {
                    state.leave_key(id, None);
                }
                state.unlink(id);
                state.touch_dir(parent, now);
            }
            found => {
                let object = found.as_ref().map(|(object, _)| object);
                tracing::warn!(session = %self.session, key = %source.key, gone = object.is_none(), "another writer replaced a file of which this server has writes and not every other byte: the writes stay, over what the other one stored");
                self.lay_over(state, id, object)?;
            }
        }
        Ok(())
    }

    /// Lays the writes of file `id` over `object`, which another writer stored where its other
    /// bytes were; without one they are zeros.
    pub(super) fn lay_over(
        &self,
        state: &mut State,
        id: u64,
        object: Option<&StoredObject>,
    ) -> Result<()> {
        let Some(node) = state.nodes.get_mut(&id) else {
            return Ok(());
        };
        let file = self.blob_file(node)?;
        let size = node.size;
        let (Some(cached), Some(base)) = (&mut node.cached, &mut node.base) else {
            return Ok(());
        };
        match object {
            Some(object) => {
                base.etag.clone_from(&object.etag);
                base.size = object.size;
                base.limit = base.limit.min(object.size);
                cached.turn(Part::Held, Part::Missing);
                cached.stale = true;
            }
            None => {
                base.limit = 0;
                cached.turn(Part::Held, Part::Own);
            }
        }
        cached.epoch += 1;
        cached.coming.clear();
        let grid = cached.grid;
        let past = grid.over(0, base.limit).end;
        while let Some(at) = cached.first_missing(past..usize::MAX) {
            if cached.stale {
                let start = grid.start(at);
                let zeroed = zero(&file, start..start + grid.length(at, size) as u64);
                zeroed.context(FileSnafu {
                    what: "write",
                    path: self.blob_path(cached.id),
                })?;
            }
            cached.set(at..at + 1, Part::Own);
        }
        if cached.mapped {
            self.write_map(cached)?;
        }
        let held = cached.held(size);
        node.base = node.base.take().filter(|base| base.limit > 0);
        state.set_held(id, held);
        let written = state.nodes.get(&id).and_then(|node| node.written);
        state.owe(id, written);
        state.unsaved.extend(state.key_of(id));
        Ok(())
    }

    /// Has the cache hold file `id` whole, so that it needs no object of the store any more.
    pub(super) async fn hold_whole(&self, id: u64) -> Result<(), Lack> {
        let need = Need::Parts(0..usize::MAX);
        self.with(id, &need, |state| {
            if let Some(node) = state.nodes.get_mut(&id)
                && let Some(cached) = &mut node.cached
            {
                cached.turn(Part::Held, Part::Own);
                node.base = None;
            }
            state.unsaved.extend(state.key_of(id));
            self.save(state)
        })
        .await
    }
}

/// The first part that the cache lacks of what `need` says.
fn lacks(node: &Node, need: &Need) -> Option<usize> {
    let cached = node.cached.as_ref()?;
    let grid = cached.grid;
    match need {
        Need::Read { offset, length } => cached.first_missing(grid.over(*offset, *length)),
        Need::Parts(parts) => cached.first_missing(parts.clone()),
        Need::Write { offset, end } => {
            let parts = grid.over(*offset, end - offset);
            let edges = [parts.start, parts.end.saturating_sub(1)];
            let mut edges = edges.into_iter().filter(|part| parts.contains(part));
            edges.find(|part| {
                let rest = grid.start(part + 1).min(node.size);
                let replaced = *offset <= grid.start(*part) && *end >= rest;
                cached.part(*part) == Some(Part::Missing) && !replaced
            })
        }
    }
}

#[cfg(test)]
#[path = "fetch.test.rs"]
mod tests;

//! The write-back of a volume: what the cache owes the store, sent in an order in which the
//! store always has a whole copy of every file.
//!
//! A pass uploads the owed files, stores the markers, then deletes. A file that replaces the
//! object holding another file's one stored copy waits until that file is stored under its new
//! key, and so does the delete of such an object. Two files that took each other's name wait for
//! each other: one of them goes first, once the cache has the other one whole.
//!
//! A file of more than 16 MiB goes up in parts, and the store itself copies those that no
//! client wrote from the object that has them: a rename sends no byte of a large file, and a
//! write into one sends the parts around it.
//!
//! The metadata of an object says which upload stored it. An upload whose answer was lost finds
//! its object by that, and a file that was renamed or removed meanwhile takes it from the store.
//! They say the file's mode, owner and times too ([`crate::stated`]): where a client changed
//! these alone, the store copies the object onto itself with the new ones.

use std::collections::BTreeSet;
use std::ops::Range;
use std::os::unix::fs::FileExt;
use std::time::Instant;

use bytes::Bytes;
use futures_util::{StreamExt, stream};
use sha2::{Digest, Sha256};
use snafu::ResultExt;
use tokio::sync::Semaphore;

use super::cached::{Base, Part};
use super::fetch::{Need, Source};
use super::state::{Doomed, Fields, Node, Retry, Said, State, split_key};
use super::{Kind, MAX_NAME, Sizes, Status, Volume, WRITE_BACK_DELAY, WRITE_BACK_LATEST};
use crate::error::{DamagedSnafu, FileSnafu, Result};
use crate::protocol::{Fault, Owing};
use crate::store::{Amended, Copied, Metadata, Replaces, Store, StoredObject, Tag, Written};

/// The changes of a volume in flight while it serves, and at its stop.
const SERVING: usize = 4;
const STOPPING: usize = 16;

/// How often one upload starts over: its file changed, or what it replaces did.
const TRIES: usize = 4;

/// The copies of one upload that the store makes at once.
const COPIES: usize = 4;

/// The name under which an object's metadata says which upload stored it.
const MARK: &str = "agentrun-upload";

/// What the metadata of a server's uploads begins with: the session's own part, then this
/// server's of it.
pub(super) fn mark_of(session: &str, server: u64) -> String {
    let digest = Sha256::digest(session);
    let mut head = [0u8; 8];
    head.copy_from_slice(&digest[..8]);
    format!("{:016x}-{server:016x}", u64::from_be_bytes(head))
}

/// What a write-back pass did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flushed {
    /// Files uploaded, keys deleted and markers stored.
    pub sent: u64,
    /// What the cache still owes the store.
    pub owed: u64,
    /// Whether the store refused a change for the session's credential or bucket: no later pass
    /// with the same ones sends it.
    pub refused: bool,
    /// Files that met another writer's version and took a name of their own.
    pub conflicts: u64,
}

impl Flushed {
    fn add(&mut self, what: &'static str, key: &str, sent: Result<bool>) {
        match sent {
            Ok(true) => self.sent += 1,
            Ok(false) => {}
            Err(error) => {
                self.refused |= error.fault() == Fault::Request;
                tracing::warn!(%key, error = %error.chain(), "{what} failed");
            }
        }
    }
}

/// One file to upload.
struct Upload {
    id: u64,
    key: String,
    /// The file that waits for this one as this one does for it.
    other: Option<u64>,
}

/// What an upload sends of a file as it is now.
struct Plan {
    generation: u64,
    blob: u64,
    size: u64,
    replaces: Replaces,
    /// Whether an earlier upload to the key ended without an answer.
    doubted: bool,
    /// The object's metadata, which say which upload it is, and whether this server knows all
    /// that they are to say.
    metadata: Metadata,
    is_known: bool,
    /// The store has the file's bytes under its key already, as this object.
    there: Option<Tag>,
    /// That object lacks what `metadata` say.
    amends: bool,
    /// The parts of it, where it is too large for one request, and the object that some of them
    /// are copied from.
    pieces: Vec<Piece>,
    source: Option<Source>,
}

/// One part of an upload.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Piece {
    bytes: Range<u64>,
    /// The store copies it.
    is_copy: bool,
}

/// How a try to upload a file went.
enum Sent {
    /// To be planned again: the file changed, or the object that it takes parts from.
    Over,
    /// The store does not change the metadata of the object that it has.
    Whole,
    Written(Written),
}

impl Volume {
    /// What the cache owes the store.
    pub fn owed(&self) -> u64 {
        self.state.lock().owed() as u64
    }

    /// What the cache owes the store, with its bytes and its age.
    pub fn owing(&self) -> Owing {
        let state = self.state.lock();
        let files = state.owing.iter().filter_map(|id| state.nodes.get(id));
        let oldest = files.filter_map(|node| node.owed_since).min();
        Owing {
            changes: state.owed() as u64,
            bytes: state.owed_bytes,
            oldest_secs: oldest.map_or(0, |since| since.elapsed().as_secs()),
        }
    }

    /// How many files met another writer's version since the server began.
    pub fn conflicts(&self) -> u64 {
        self.state.lock().conflicts
    }

    /// One write-back pass: each owed file that is due, the markers, then the deletes. `all` has
    /// every one be due; else a file is once it was quiet for [`WRITE_BACK_DELAY`], was owed for
    /// [`WRITE_BACK_LATEST`], or the cache is short of room. A change that fails stays owed, and
    /// the wait before its next try grows with each failure.
    pub async fn flush(&self, all: bool) -> Flushed {
        let _one = self.flushing.lock().await;
        let store = self.store();
        let at_once = if all { STOPPING } else { SERVING };
        let conflicts = self.conflicts();
        let mut pass = Flushed::default();
        let mut tried = BTreeSet::new();
        loop {
            let ready = self.ready(all, &mut tried);
            if ready.is_empty() {
                break;
            }
            let uploads = ready.into_iter().map(|upload| self.upload(&store, upload));
            let mut sent = stream::iter(uploads.collect::<Vec<_>>()).buffer_unordered(at_once);
            while let Some((key, sent)) = sent.next().await {
                pass.add("an upload to the store", &key, sent);
            }
        }
        let markers = self.due(|state, now| {
            let due = |retry: &Retry| all || retry.is_due(now);
            let markers = state.markers.iter();
            let markers = markers.filter(|(_, marker)| due(&marker.retry));
            markers.map(|(key, _)| key.clone()).collect()
        });
        let puts = markers.into_iter().map(|key| self.put_marker(&store, key));
        let mut sent = stream::iter(puts.collect::<Vec<_>>()).buffer_unordered(at_once);
        while let Some((key, sent)) = sent.next().await {
            pass.add("a marker's put", &key, sent);
        }
        let deletes = self.due(|state, now| {
            let due = |doomed: &Doomed| {
                (all || doomed.retry.is_due(now)) && state.awaited(doomed.after).is_none()
            };
            // A marker that still says something of a directory stays until it was read.
            let deletes = state.deletes.iter();
            let deletes = deletes.filter(|(key, _)| !state.markers.is_read_from(key));
            let deletes = deletes.filter(|(_, doomed)| due(doomed));
            deletes.map(|(key, _)| key.clone()).collect()
        });
        let deletes = deletes.into_iter().map(|key| self.delete(&store, key));
        let mut sent = stream::iter(deletes.collect::<Vec<_>>()).buffer_unordered(at_once);
        while let Some((key, sent)) = sent.next().await {
            pass.add("a delete from the store", &key, sent);
        }
        pass.owed = self.owed();
        pass.conflicts = self.conflicts() - conflicts;
        pass
    }

    fn due(&self, pick: impl Fn(&State, Instant) -> Vec<String>) -> Vec<String> {
        pick(&self.state.lock(), Instant::now())
    }

    /// The files to upload next, the smallest first: those that are due, wait for no other and
    /// were not tried in this pass.
    fn ready(&self, all: bool, tried: &mut BTreeSet<(u64, String)>) -> Vec<Upload> {
        let state = self.state.lock();
        let now = Instant::now();
        let pressed = state.owed_bytes >= self.cache_max / 4 || state.cached > self.cache_max;
        let mut free = Vec::new();
        let mut waiting = Vec::new();
        for id in &state.owing {
            let Some(node) = state.nodes.get(id) else {
                continue;
            };
            let quiet = node
                .written
                .is_none_or(|at| at.elapsed() >= WRITE_BACK_DELAY);
            let late = node
                .owed_since
                .is_none_or(|at| at.elapsed() >= WRITE_BACK_LATEST);
            // Its client removes a file it holds open once it closes it.
            let soon = (quiet || pressed) && !node.is_held_open();
            if !(all || (soon || late) && node.retry.is_due(now)) {
                continue;
            }
            let Some(key) = state.key_of(*id) else {
                continue;
            };
            if tried.contains(&(*id, key.clone())) {
                continue;
            }
            let other = state.awaited(node.after);
            let upload = Upload {
                id: *id,
                key,
                other,
            };
            let ready = if other.is_none() {
                &mut free
            } else {
                &mut waiting
            };
            ready.push((node.held, upload));
        }
        if free.is_empty() {
            waiting.retain(|(_, upload)| state.waits_for_itself(upload.id));
            waiting.truncate(1);
            free = waiting;
        }
        free.sort_by_key(|(held, upload)| (*held, upload.id));
        let free: Vec<Upload> = free.into_iter().map(|(_, upload)| upload).collect();
        tried.extend(free.iter().map(|upload| (upload.id, upload.key.clone())));
        free
    }

    async fn upload(&self, store: &Store, upload: Upload) -> (String, Result<bool>) {
        let _permit = self.uploads.acquire().await;
        let sent = self.upload_over(store, &upload).await;
        if let Some(node) = self.state.lock().nodes.get_mut(&upload.id) {
            node.landing = false;
            if sent.is_err() {
                node.retry.failed();
            }
        }
        self.progress.notify_waiters();
        (upload.key, sent)
    }

    /// Uploads a file over what it replaces. Where the store holds something else by now, that
    /// stays.
    async fn upload_over(&self, store: &Store, upload: &Upload) -> Result<bool> {
        if let Some(other) = upload.other {
            // Its one stored copy is what this file replaces.
            match self.hold_whole(other).await {
                Err(lack) if lack.status != Status::Stale => return Err(lack.error(&upload.key)),
                _ => {}
            }
        }
        let mut is_whole = false;
        for _ in 0..TRIES {
            let Some(plan) = self.plan(store, upload, is_whole) else {
                // Removed or renamed while the pass ran.
                return Ok(false);
            };
            if plan.there.is_some() && !plan.amends {
                self.stored(upload, &plan, plan.there.clone());
                return Ok(true);
            }
            if !plan.is_known && !plan.amends {
                // The new object says what the old one did.
                match self.look(upload.id).await {
                    Err(lack) if lack.status == Status::Stale => return Ok(false),
                    Err(lack) => return Err(lack.error(&upload.key)),
                    Ok(()) => continue,
                }
            }
            let failed = match self.send(store, upload, &plan).await {
                Ok(Sent::Over) => continue,
                Ok(Sent::Whole) => {
                    is_whole = true;
                    continue;
                }
                Ok(Sent::Written(Written::Stored(etag))) => {
                    self.stored(upload, &plan, etag);
                    return Ok(true);
                }
                Ok(Sent::Written(Written::Refused)) => None,
                Ok(Sent::Written(Written::Vanished)) => Some(
                    DamagedSnafu {
                        what: "an upload",
                        reason: format!("the store forgot the upload of {}", upload.key),
                    }
                    .build(),
                ),
                Err(error) => Some(error),
            };
            let found = match (store.head(&upload.key).await, failed) {
                (Ok(found), None) => found,
                (Err(error), None) => return Err(error),
                // Its answer may be lost alone.
                (found, Some(error)) => match found {
                    Ok(Some((object, metadata))) if plan.is_mark_of(&metadata) => {
                        Some((object, metadata))
                    }
                    _ => return Err(error),
                },
            };
            match found {
                Some((object, metadata)) if plan.is_mark_of(&metadata) => {
                    self.stored(upload, &plan, object.etag);
                    return Ok(true);
                }
                // An earlier upload of this server landed after all.
                Some((object, metadata)) if plan.doubted && self.is_own(&metadata) => {
                    self.replaces(upload, &plan, Replaces::Object(object.etag));
                }
                Some((object, _)) if plan.replaces == Replaces::Object(object.etag.clone()) => {}
                found if plan.amends => {
                    // The change of the metadata is of the other writer's version from now on, and
                    // of nothing where that one removed the file.
                    if let Some(source) = &plan.source {
                        self.looked_again(source, found)?;
                    }
                }
                // What it was to replace is gone.
                None => self.replaces(upload, &plan, Replaces::Nothing),
                Some((object, _)) => {
                    self.give_way(upload, &object).await?;
                    return Ok(false);
                }
            }
        }
        // It changes as fast as this one looks: the next pass looks again.
        Ok(false)
    }

    /// Whether an object with `metadata` is one that a server of this session stored.
    pub(super) fn is_own(&self, metadata: &Metadata) -> bool {
        let session = |mark: &str| mark.split_once('-').map(|(session, _)| session.to_owned());
        let mark = metadata.get(MARK).and_then(|mark| session(mark));
        mark.is_some() && mark == session(&self.mark)
    }

    /// What is to be sent of the file as it is now; `None` where it left its key, or the store
    /// has it.
    fn plan(&self, store: &Store, upload: &Upload, is_whole: bool) -> Option<Plan> {
        let mut state = self.state.lock();
        if state.key_of(upload.id).as_deref() != Some(&upload.key) {
            return None;
        }
        let source = Source::of(&state, upload.id);
        let keeps = state.keeps;
        let node = state.nodes.get_mut(&upload.id)?;
        node.landing = false;
        if node.owed == 0 {
            return None;
        }
        let is_there = |base: &&Base| base.key.is_none() && node.stored && node.etag == base.etag;
        let there = node.base.as_ref().filter(|_| node.is_untouched());
        let there = there.filter(is_there).and_then(|base| base.etag.clone());
        let is_amended = !node.set.is_empty();
        let amends = there.is_some() && is_amended && !is_whole && node.size <= self.sizes.copy;
        let there = there.filter(|_| amends || !is_amended);
        let stated = if amends {
            node.fields_set()
        } else {
            node.all_stated()
        };
        let mut metadata = if keeps {
            stated.metadata(node.kind)
        } else {
            Metadata::new()
        };
        metadata.insert(MARK.to_owned(), format!("{}-{:x}", self.mark, node.owed));
        let (size, limit) = (node.size, node.base.as_ref().map(|base| base.limit));
        let limit = limit.filter(|_| store.copies()).unwrap_or(0);
        let cached = node.cached.as_mut()?;
        cached.turn(Part::Own, Part::Sent);
        cached.cut = u64::MAX;
        let copies = |bytes: &Range<u64>| {
            bytes.end <= limit
                && !cached.owns(cached.grid.over(bytes.start, bytes.end - bytes.start))
        };
        let pieces = if size <= self.sizes.upload {
            Vec::new()
        } else {
            pieces_of(size, self.sizes, copies)
        };
        let blob = cached.id;
        Some(Plan {
            generation: node.owed,
            blob,
            size,
            replaces: node.replaces(),
            doubted: node.doubt,
            metadata,
            is_known: node.is_known(),
            there,
            amends,
            pieces,
            source,
        })
    }

    async fn send(&self, store: &Store, upload: &Upload, plan: &Plan) -> Result<Sent> {
        if let Some(there) = plan.there.as_ref().filter(|_| plan.amends) {
            self.lands(upload);
            let amended = store.amend(&upload.key, there, &plan.metadata);
            return Ok(match amended.await? {
                Amended::Stored(etag) => Sent::Written(Written::Stored(etag)),
                Amended::Refused => Sent::Written(Written::Refused),
                Amended::Unable => Sent::Whole,
            });
        }
        if plan.size <= self.sizes.upload {
            let Some(body) = self.bytes_of(upload, plan, 0..plan.size).await? else {
                return Ok(Sent::Over);
            };
            self.lands(upload);
            let put = store.put(&upload.key, body, &plan.metadata, &plan.replaces);
            return put.await.map(Sent::Written);
        }
        let parts = store.begin(&upload.key, &plan.metadata).await?;
        let sent = self.send_parts(store, upload, plan, &parts).await;
        if !matches!(sent, Ok(Sent::Written(Written::Stored(_)))) {
            // Parts that stay are stored and paid for, and no listing shows them.
            store.abort(&upload.key, &parts).await;
        }
        sent
    }

    async fn send_parts(
        &self,
        store: &Store,
        upload: &Upload,
        plan: &Plan,
        to: &str,
    ) -> Result<Sent> {
        // One part at a time is in memory.
        let one = &Semaphore::new(1);
        let send = |(number, piece): (u32, &Piece)| {
            let bytes = piece.bytes.clone();
            let copied = plan.source.as_ref().filter(|_| piece.is_copy);
            async move {
                let Some(source) = copied else {
                    let _one = one.acquire().await;
                    let Some(body) = self.bytes_of(upload, plan, bytes).await? else {
                        return Ok(None);
                    };
                    let sent = store.send_part(&upload.key, to, number, body);
                    return sent.await.map(|tag| Some((number, tag)));
                };
                let from = (source.key.as_str(), source.base.etag.as_deref());
                let range = (bytes.start, bytes.end - bytes.start);
                match store
                    .copy_part(from, range, &upload.key, to, number)
                    .await?
                {
                    Copied::Part(tag) => Ok(Some((number, tag))),
                    Copied::Changed => {
                        self.look_again(store, source).await?;
                        Ok(None)
                    }
                    Copied::Unable => Ok(None),
                }
            }
        };
        let mut parts = Vec::with_capacity(plan.pieces.len());
        let mut sent = stream::iter((1u32..).zip(&plan.pieces).map(send)).buffered(COPIES);
        while let Some(part) = sent.next().await {
            match part {
                Ok(Some(part)) => parts.push(part),
                Ok(None) => return Ok(Sent::Over),
                Err(error) => return Err(error),
            }
        }
        drop(sent);
        self.lands(upload);
        let completed = store.complete(&upload.key, to, &parts, &plan.replaces);
        completed.await.map(Sent::Written)
    }

    /// Records that the write of `upload` goes to the store: until its answer is known, its
    /// object may be there.
    fn lands(&self, upload: &Upload) {
        if let Some(node) = self.state.lock().nodes.get_mut(&upload.id) {
            node.landing = true;
            node.doubt = true;
        }
    }

    /// The `bytes` of the file; `None` where it lost some of them since it was planned.
    async fn bytes_of(
        &self,
        upload: &Upload,
        plan: &Plan,
        bytes: Range<u64>,
    ) -> Result<Option<Bytes>> {
        let length = bytes.end - bytes.start;
        let need = Need::Parts(self.sizes.grid().over(bytes.start, length));
        let opened = self.with(upload.id, &need, |state| {
            let node = state.nodes.get(&upload.id).ok_or(Status::Stale)?;
            let is_it = node.cached.as_ref().is_some_and(|c| c.id == plan.blob);
            let file = self.open_blob(node).map_err(|_| Status::Io)?;
            Ok(file.filter(|_| is_it && node.size >= bytes.end))
        });
        let file = match opened.await {
            Ok(Some(file)) => file,
            Ok(None) if length == 0 => return Ok(Some(Bytes::new())),
            Ok(None) => return Ok(None),
            Err(lack) if lack.status == Status::Stale => return Ok(None),
            Err(lack) => return Err(lack.error(&upload.key)),
        };
        let mut read = vec![0u8; usize::try_from(length).unwrap_or(0)];
        let reading = tokio::task::spawn_blocking(move || {
            file.read_exact_at(&mut read, bytes.start).map(|()| read)
        });
        match reading
            .await
            .unwrap_or_else(|e| Err(std::io::Error::other(e)))
        {
            Ok(read) => Ok(Some(Bytes::from(read))),
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => Ok(None),
            Err(error) => Err(error).context(FileSnafu {
                what: "read",
                path: self.blob_path(plan.blob),
            }),
        }
    }

    /// Takes in what the store holds under the key of `upload`, which it did not say of itself.
    fn replaces(&self, upload: &Upload, plan: &Plan, replaces: Replaces) {
        let mut state = self.state.lock();
        if state.key_of(upload.id).as_deref() != Some(&upload.key) {
            return;
        }
        if let Some(node) = state.nodes.get_mut(&upload.id) {
            // The store answered the last write: it did not land.
            node.landing = false;
            node.doubt = plan.doubted;
            let etag = match replaces {
                Replaces::Nothing => None,
                Replaces::Object(etag) => Some(etag),
            };
            node.stored = etag.is_some();
            node.etag = etag.flatten();
            node.stored_at = None;
        }
        state.unsaved.insert(upload.key.clone());
        let _ = self.save(&mut state);
    }

    /// Takes in that the store holds `upload` as `plan` says it, as the object `etag`.
    fn stored(&self, upload: &Upload, plan: &Plan, etag: Option<Tag>) {
        let mut state = self.state.lock();
        let at_key = state.key_of(upload.id).as_deref() == Some(&upload.key);
        let mut holds = false;
        if let Some(node) = state.nodes.get_mut(&upload.id) {
            holds = node.lies_in_upload(plan, (!at_key).then_some(&upload.key), &etag);
            node.landing = false;
        }
        match state.nodes.get_mut(&upload.id) {
            Some(node) if at_key => {
                node.stored = true;
                node.etag = etag;
                node.stored_at = None;
                node.after = None;
                node.moved &= !holds;
                node.doubt = false;
                node.retry = Retry::default();
                if node.owed == plan.generation {
                    node.set = Fields::default();
                    state.settle(upload.id);
                    state.leave_if_empty(upload.id);
                } else {
                    node.owed_since = Some(Instant::now());
                }
            }
            // Renamed or removed while it went up.
            left => {
                let after = holds.then_some(upload.id);
                if let Some(node) = left {
                    node.moved |= holds;
                }
                match state.file_at(&upload.key) {
                    Some(id) => {
                        if let Some(node) = state.nodes.get_mut(&id) {
                            node.stored = true;
                            node.etag = etag;
                            node.stored_at = None;
                            node.after = after;
                        }
                    }
                    None => {
                        let doomed = Doomed {
                            etag,
                            after,
                            ..Doomed::default()
                        };
                        state.deletes.insert(upload.key.clone(), doomed);
                    }
                }
                let now_at = state.key_of(upload.id);
                state.unsaved.extend(now_at);
            }
        }
        state.unsaved.insert(upload.key.clone());
        let _ = self.save(&mut state);
        self.evict(&mut state, self.cache_max);
    }

    /// Leaves the name of `upload` to `object`, which another writer stored under it, and gives
    /// the file a name of its own beside it: both writers were told that their bytes are kept.
    /// A program that has the file open goes on in the file it wrote.
    async fn give_way(&self, upload: &Upload, object: &StoredObject) -> Result<()> {
        let is_at_key = |state: &State| state.key_of(upload.id).as_deref() == Some(&upload.key);
        let was_in = |node: &Node| {
            node.base.as_ref().is_some_and(|base| base.key.is_none())
                && node
                    .cached
                    .as_ref()
                    .is_some_and(|cached| !cached.is_whole())
        };
        let lacks = {
            let mut state = self.state.lock();
            let lacks = is_at_key(&state) && state.nodes.get(&upload.id).is_some_and(was_in);
            if lacks {
                self.lay_over(&mut state, upload.id, Some(object))?;
                self.record(&mut state)?;
            }
            lacks
        };
        if lacks && let Err(lack) = self.hold_whole(upload.id).await {
            return Err(lack.error(&upload.key));
        }
        let mut state = self.state.lock();
        if !is_at_key(&state) {
            return Ok(());
        }
        let Some(node) = state.nodes.get(&upload.id) else {
            return Ok(());
        };
        let parent = node.parent;
        let own = (node.mode, node.uid, node.gid);
        let Some(name) = self.free_name(&state, parent, &upload.key) else {
            return Ok(());
        };
        tracing::error!(session = %self.session, key = %upload.key, kept_as = %name, "another writer replaced a file while it was written here: its object stays, and this server's bytes take a name of their own");
        let now = state.now();
        if let Some(node) = state.nodes.get_mut(&upload.id) {
            node.stored = false;
            node.etag = None;
            node.after = None;
            node.doubt = false;
            node.landing = false;
            // What the file had of the key's object before, the cache has too.
            node.base = node.base.take().filter(|base| base.key.is_some());
        }
        state.detach(upload.id);
        state.attach(upload.id, parent, &name);
        state.take_key(upload.id);
        let (_, name) = split_key(&upload.key);
        let id = state.insert(parent, name, Kind::File, now);
        let keeps = state.keeps;
        if let Some(node) = state.nodes.get_mut(&id) {
            node.shows(object, now);
            if keeps {
                node.said = Said::Unread;
            } else {
                (node.mode, node.uid, node.gid) = own;
            }
        }
        state.relog(id);
        state.touch_dir(parent, now);
        state.conflicts += 1;
        state.unsaved.insert(upload.key.clone());
        let _ = self.save(&mut state);
        Ok(())
    }

    /// A name no entry of `dir` has, for the file at `key`.
    fn free_name(&self, state: &State, dir: u64, key: &str) -> Option<String> {
        let (dirs, name) = split_key(key);
        let siblings = &state.nodes.get(&dir)?.children;
        (0..1_000u32).find_map(|number| {
            let mut end = format!(".conflict-{}", self.session);
            if number > 0 {
                end.push_str(&format!("-{number}"));
            }
            let mut most = MAX_NAME.checked_sub(end.len())?.min(name.len());
            loop {
                most = name.floor_char_boundary(most);
                let named = format!("{}{end}", &name[..most]);
                if self.store().takes(&format!("{dirs}/{named}")) {
                    let whole = format!("{dirs}/{named}");
                    let owed = state.deletes.contains_key(whole.trim_start_matches('/'));
                    return (!siblings.contains_key(&named) && !owed).then_some(named);
                }
                most = most.checked_sub(1)?;
            }
        })
    }

    async fn put_marker(&self, store: &Store, key: String) -> (String, Result<bool>) {
        let put = self.put_marker_as_it_is(store, &key).await;
        let mut state = self.state.lock();
        let turn = state.markers.get(&key).map(|marker| marker.turn);
        match (&put, turn) {
            (Err(_), _) => {
                if let Some(retry) = state.markers.retry_mut(&key) {
                    retry.failed();
                }
            }
            // It went before its marker was stored.
            (Ok(None), _) => {}
            (Ok(Some(stored)), Some(turn)) => {
                let is_same = *stored == turn;
                if is_same {
                    state.markers.remove(&key);
                }
                if let Some(id) = state.find(&key)
                    && let Some(dir) = state.nodes.get_mut(&id)
                {
                    dir.stored = true;
                    dir.stored_at = None;
                    if is_same {
                        dir.set = Fields::default();
                    }
                }
            }
            (Ok(Some(_)), None) => {
                // The directory went while its marker was stored.
                state.deletes.entry(key.clone()).or_default();
            }
        }
        state.unsaved.insert(key.clone());
        let _ = self.save(&mut state);
        (key, put.map(|stored| stored.is_some()))
    }

    /// Stores the marker `key` with what this server knows of its directory; answers which turn
    /// of it that was, `None` where the directory left the name before. What the object that it
    /// replaces says of a directory that had the name before is read first, and in the journal.
    async fn put_marker_as_it_is(&self, store: &Store, key: &str) -> Result<Option<u64>> {
        let (turn, metadata) = loop {
            let unread = {
                let mut state = self.state.lock();
                let Some(turn) = state.markers.get(key).map(|marker| marker.turn) else {
                    return Ok(None);
                };
                let Some(unread) = state.unread_before(key) else {
                    self.record(&mut state)?;
                    let dir = state.find(key).and_then(|id| state.nodes.get(&id));
                    let stated = dir.filter(|_| state.keeps).map(Node::all_stated);
                    let metadata = stated.map(|stated| stated.metadata(Kind::Dir));
                    break (turn, metadata.unwrap_or_default());
                };
                unread
            };
            match self.look(unread).await {
                Err(lack) if lack.status != Status::Stale => return Err(lack.error(key)),
                _ => {}
            }
        };
        store.put_marker(key, &metadata).await?;
        Ok(Some(turn))
    }

    async fn delete(&self, store: &Store, key: String) -> (String, Result<bool>) {
        let doomed = match self.state.lock().deletes.get(&key) {
            Some(doomed) => doomed.clone(),
            None => return (key, Ok(false)),
        };
        let deleted = self.delete_doomed(store, &key, &doomed).await;
        let mut state = self.state.lock();
        match &deleted {
            Err(_) => {
                if let Some(doomed) = state.deletes.get_mut(&key) {
                    doomed.retry.failed();
                }
            }
            Ok(gone) => {
                if !gone {
                    tracing::warn!(session = %self.session, %key, "a file was removed here and replaced by another writer: the other writer's object stays");
                }
                if state
                    .deletes
                    .get(&key)
                    .is_some_and(|d| d.etag == doomed.etag)
                {
                    state.deletes.remove(&key);
                } else if key.ends_with('/')
                    && let Some(id) = state.find(&key)
                {
                    // Made again while its marker was deleted.
                    if let Some(dir) = state.nodes.get_mut(&id) {
                        dir.stored = false;
                    }
                    state.keep_if_emptied(id);
                }
            }
        }
        state.unsaved.insert(key.clone());
        let _ = self.save(&mut state);
        (key, deleted.map(|_| true))
    }

    /// Deletes the object under `key` that `doomed` says; `false` where another writer's is
    /// there, which stays.
    async fn delete_doomed(&self, store: &Store, key: &str, doomed: &Doomed) -> Result<bool> {
        if !doomed.doubt {
            return store.delete(key, doomed.etag.as_deref()).await;
        }
        let known =
            |etag: &Option<Tag>| !doomed.absent && (doomed.etag.is_none() || doomed.etag == *etag);
        match store.head(key).await? {
            None => Ok(true),
            Some((object, metadata)) if self.is_own(&metadata) || known(&object.etag) => {
                store.delete(key, object.etag.as_deref()).await
            }
            Some(_) => Ok(false),
        }
    }
}

impl Plan {
    /// Whether `metadata` are of the object that this upload stored.
    fn is_mark_of(&self, metadata: &Metadata) -> bool {
        metadata.get(MARK) == self.metadata.get(MARK)
    }
}

impl Node {
    /// Takes the object that `plan` was stored as for the one that has the file's bytes, under
    /// `key` where the file is under another one by now; `false` where the file is another
    /// version since.
    fn lies_in_upload(&mut self, plan: &Plan, key: Option<&String>, etag: &Option<Tag>) -> bool {
        let Some(cached) = self.cached.as_mut().filter(|c| c.id == plan.blob) else {
            return false;
        };
        cached.turn(Part::Sent, Part::Held);
        self.base = Some(Base {
            key: key.map(|key| key.as_str().into()),
            etag: etag.clone(),
            size: plan.size,
            limit: plan.size.min(cached.cut),
        });
        true
    }
}

/// The parts of an upload of `size` bytes, of which `copies` says whether the store can copy
/// them. Copies that follow each other are one, up to the size of one.
fn pieces_of(size: u64, sizes: Sizes, copies: impl Fn(&Range<u64>) -> bool) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut at = 0;
    while at < size {
        let bytes = at..size.min(at + sizes.upload);
        at = bytes.end;
        let is_copy = copies(&bytes);
        match pieces.last_mut().filter(|last| last.is_copy && is_copy) {
            Some(last) if bytes.end - last.bytes.start <= sizes.copy => last.bytes.end = bytes.end,
            _ => pieces.push(Piece { bytes, is_copy }),
        }
    }
    pieces
}

#[cfg(test)]
#[path = "write_back.test.rs"]
mod tests;

//! The write-back of a volume: what the cache owes the store, sent in an order in which the
//! store always has a whole copy of every file.
//!
//! A pass uploads the owed files, stores the markers, then deletes. A file that replaces the
//! object holding another file's one stored copy waits until that file is stored under its new
//! key, and so does the delete of such an object. Two files that took each other's name wait for
//! each other: one of them goes first, its other copy being in the cache.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Instant;

use futures_util::{StreamExt, stream};

use super::state::{Doomed, Retry, State, split_key};
use super::{Kind, MAX_NAME, Volume, WRITE_BACK_DELAY, WRITE_BACK_LATEST};
use crate::error::{MountServerError, Result};
use crate::protocol::{Fault, Owing};
use crate::store::{Replaces, Store, StoredObject, Versioned};

/// The changes of a volume in flight while it serves, and at its stop.
const SERVING: usize = 4;
const STOPPING: usize = 16;

/// How often one upload looks again at what it replaces.
const TRIES: usize = 3;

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
    generation: u64,
    path: PathBuf,
    replaces: Replaces,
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
            let markers = state.markers.iter().filter(|(_, retry)| due(retry));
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
            let deletes = state.deletes.iter().filter(|(_, doomed)| due(doomed));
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
            let (Some(key), Some(blob)) = (state.key_of(*id), node.blob) else {
                continue;
            };
            if tried.contains(&(*id, key.clone())) {
                continue;
            }
            let upload = Upload {
                id: *id,
                key,
                generation: node.owed,
                path: self.blob_path(blob),
                replaces: node.replaces(),
            };
            if state.awaited(node.after).is_none() {
                free.push((node.held, upload));
            } else {
                waiting.push((node.held, upload));
            }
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
        if sent.is_err()
            && let Some(node) = self.state.lock().nodes.get_mut(&upload.id)
        {
            node.retry.failed();
        }
        self.progress.notify_waiters();
        (upload.key, sent)
    }

    /// Uploads a file over what it replaces. Where the store holds something else by now, that
    /// stays.
    async fn upload_over(&self, store: &Store, upload: &Upload) -> Result<bool> {
        let mut replaces = upload.replaces.clone();
        for _ in 0..TRIES {
            match store.put_file(&upload.key, &upload.path, &replaces).await {
                Ok(Versioned::Done(etag)) => {
                    self.stored(upload, etag);
                    return Ok(true);
                }
                // The object that it replaces is gone.
                Ok(Versioned::Changed(None)) => replaces = Replaces::Nothing,
                Ok(Versioned::Changed(Some(object))) => {
                    self.give_way(upload, &object);
                    return Ok(false);
                }
                // Removed while the pass ran.
                Err(MountServerError::File { .. }) if !self.is_current(upload) => {
                    return Ok(false);
                }
                Err(error) => return Err(error),
            }
        }
        // Another writer replaces the object as fast as this one looks: the next pass looks
        // again.
        Ok(false)
    }

    fn is_current(&self, upload: &Upload) -> bool {
        let state = self.state.lock();
        let node = state.nodes.get(&upload.id);
        node.is_some_and(|node| node.owed == upload.generation)
            && state.key_of(upload.id).as_deref() == Some(&upload.key)
    }

    /// Takes in that the store holds `upload`, as the object `etag`.
    fn stored(&self, upload: &Upload, etag: Option<String>) {
        let mut state = self.state.lock();
        let at_key = state.key_of(upload.id).as_deref() == Some(&upload.key);
        match state.nodes.get_mut(&upload.id) {
            Some(node) if at_key => {
                node.stored = true;
                node.etag = etag;
                node.stored_at = None;
                node.after = None;
                node.moved = false;
                node.retry = Retry::default();
                if node.owed == upload.generation {
                    state.settle(upload.id);
                } else {
                    node.owed_since = Some(Instant::now());
                }
            }
            // Renamed or removed while it went up.
            left => {
                let after = left.is_some().then_some(upload.id);
                if let Some(node) = left {
                    node.moved = true;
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
                            retry: Retry::default(),
                        };
                        state.deletes.insert(upload.key.clone(), doomed);
                    }
                }
            }
        }
        state.unsaved.insert(upload.key.clone());
        let _ = self.save(&mut state);
        self.evict(&mut state, self.cache_max);
    }

    /// Leaves the name of `upload` to `object`, which another writer stored under it, and gives
    /// the file a name of its own beside it: both writers were told that their bytes are kept.
    /// A program that has the file open goes on in the file it wrote.
    fn give_way(&self, upload: &Upload, object: &StoredObject) {
        let mut state = self.state.lock();
        if state.key_of(upload.id).as_deref() != Some(&upload.key) {
            return;
        }
        let Some(node) = state.nodes.get(&upload.id) else {
            return;
        };
        let (parent, mode, uid, gid) = (node.parent, node.mode, node.uid, node.gid);
        let Some(name) = self.free_name(&state, parent, &upload.key) else {
            return;
        };
        tracing::error!(session = %self.session, key = %upload.key, kept_as = %name, "another writer replaced a file while it was written here: its object stays, and this server's bytes take a name of their own");
        let now = state.now();
        if let Some(node) = state.nodes.get_mut(&upload.id) {
            node.stored = false;
            node.etag = None;
            node.after = None;
        }
        state.detach(upload.id);
        state.attach(upload.id, parent, &name);
        state.take_key(upload.id);
        let (_, own) = split_key(&upload.key);
        let id = state.insert(parent, own, Kind::File, now);
        if let Some(node) = state.nodes.get_mut(&id) {
            node.shows(object, now);
            (node.mode, node.uid, node.gid) = (mode, uid, gid);
        }
        state.relog(id);
        state.touch_dir(parent, now);
        state.conflicts += 1;
        state.unsaved.insert(upload.key.clone());
        let _ = self.save(&mut state);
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
        let put = store.put_marker(&key).await;
        let mut state = self.state.lock();
        if put.is_err() {
            if let Some(retry) = state.markers.get_mut(&key) {
                retry.failed();
            }
        } else if state.markers.remove(&key).is_some() {
            if let Some(id) = state.find(&key)
                && let Some(dir) = state.nodes.get_mut(&id)
            {
                dir.stored = true;
            }
        } else {
            // The directory went while its marker was stored.
            state.deletes.entry(key.clone()).or_default();
        }
        state.unsaved.insert(key.clone());
        let _ = self.save(&mut state);
        (key, put.map(|()| true))
    }

    async fn delete(&self, store: &Store, key: String) -> (String, Result<bool>) {
        let etag = match self.state.lock().deletes.get(&key) {
            Some(doomed) => doomed.etag.clone(),
            None => return (key, Ok(false)),
        };
        let deleted = store.delete(&key, etag.as_deref()).await;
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
                if state.deletes.get(&key).is_some_and(|d| d.etag == etag) {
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
}

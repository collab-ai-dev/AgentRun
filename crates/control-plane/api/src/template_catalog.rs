//! The template catalog of a replica: for each registered name, the latest version and the highest
//! version with a ready startup checkpoint, with who may read each.
//!
//! What it holds is valid by a number, never by a time. The store marks a name in every
//! transaction that changes what a read of the name answers, and the **template generation** is
//! the highest mark that is safe to read. A catalog at generation G is right as long as nothing
//! above G is known, so a store that is away costs it nothing: no write is possible meanwhile.
//!
//! One task keeps it current ([`TemplateCatalog::follow`]): it reads the catalog whole once, then
//! the changes since the generation held, each time a higher one is heard of, and everything again
//! where the store's history is another one than that of what is held. While it catches up
//! or the store does not answer, what is held goes on answering, but for a name this replica wrote
//! itself: that name waits for a generation at or above the write's own mark.
//!
//! It answers a question only as the store would. Anything else (an older version, a name it does
//! not hold, a reader the held version is not for) is "I do not know", and the caller asks on. It
//! never says that a template does not exist.

use std::path::Path;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use agentrun_domain::template_readable;
use agentrun_identity::{TemplateName, TenantId};
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{
    InternalOperationView, StoreTemplateRecord, TemplateCatalogChanges, TemplateCatalogEntry,
    TemplateCatalogPage, TemplateCatalogVersion,
};
use agentrun_internal_api::path::InternalPath;
use ahash::AHashMap;
use http::Method;
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::boot;
use crate::derived::Derived;
use crate::error::{ApiError, Result};
use crate::metrics::{AnnouncementLabel, REPLICA_METRICS};
use crate::store::StoreClient;

/// The most names held, and the most bytes of them as the store encodes them. A name past either
/// is read from the store as if there were no catalog.
pub const NAMES_MAX: usize = 200_000;
/// See [`NAMES_MAX`].
pub const BYTES_MAX: usize = 256 << 20;

/// The format of the file this build writes and reads.
const FORMAT: u32 = 2;

/// The largest file read.
const FILE_MAX: u64 = 2 * BYTES_MAX as u64;

/// The names of one page of a whole read.
const PAGE: u32 = 256;

/// The first pause and the longest after a read that failed.
const PAUSES: (Duration, Duration) = (Duration::from_secs(1), Duration::from_secs(30));

/// The first pause and the longest while the store's generation is still below one it named: an
/// older transaction holds it back for as long as it is open.
const HELD_BACK: (Duration, Duration) = (Duration::from_millis(50), Duration::from_secs(1));

/// Which version of a name a start asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Wanted {
    /// The latest.
    Latest,
    /// The highest with a ready startup checkpoint.
    Ready,
    /// This one.
    Version(u32),
}

/// One version as the catalog holds it.
#[derive(Debug, Serialize)]
struct Held {
    #[serde(serialize_with = "by_value")]
    record: Arc<StoreTemplateRecord>,
    published: bool,
    grants: Vec<String>,
    /// Whether it has a ready startup checkpoint. A version without one is as good for a boot.
    ready: bool,
}

fn by_value<S: serde::Serializer>(
    record: &Arc<StoreTemplateRecord>,
    to: S,
) -> std::result::Result<S::Ok, S::Error> {
    record.as_ref().serialize(to)
}

impl Held {
    fn of(version: TemplateCatalogVersion) -> Self {
        Held {
            record: Arc::new(version.record),
            published: version.published,
            grants: version.grants,
            ready: version.ready,
        }
    }

    fn for_reader(&self, reader: TenantId) -> Option<Arc<StoreTemplateRecord>> {
        template_readable(
            reader.as_str(),
            &self.record.owner,
            self.published,
            &self.grants,
        )
        .then(|| Arc::clone(&self.record))
    }
}

/// One name. Its fields are those of the store's entry.
#[derive(Debug, Serialize)]
struct Entry {
    owner: String,
    name: String,
    latest: Held,
    ready_snapshot: Option<Held>,
    #[serde(skip)]
    bytes: usize,
}

/// Counts what a value takes as JSON, without the text.
#[derive(Default)]
struct Counted(usize);

impl std::io::Write for Counted {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 += bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Entry {
    /// The entry and its name; `None` for a name that is none.
    fn of(entry: TemplateCatalogEntry) -> Option<(TemplateName, Self)> {
        let owner = TenantId::parse(&entry.owner).ok()?;
        let name = TemplateName::new(owner, &entry.name).ok()?;
        let mut counted = Counted::default();
        serde_json::to_writer(&mut counted, &entry).ok()?;
        let entry = Entry {
            owner: entry.owner,
            name: entry.name,
            latest: Held::of(entry.latest),
            ready_snapshot: entry.ready_snapshot.map(Held::of),
            bytes: counted.0,
        };
        Some((name, entry))
    }

    /// Whether a version held is the artifact `id` or records it as a startup checkpoint.
    fn names(&self, id: &str) -> bool {
        [Some(&self.latest), self.ready_snapshot.as_ref()]
            .into_iter()
            .flatten()
            .any(|held| {
                held.record.artifact_id == id
                    || held.record.startups.iter().any(|s| s.artifact_id == id)
            })
    }

    fn version(&self, wanted: Wanted) -> Option<&Held> {
        let ready = self.ready_snapshot.as_ref();
        match wanted {
            Wanted::Latest => Some(&self.latest),
            Wanted::Ready => ready,
            Wanted::Version(n) => [Some(&self.latest), ready]
                .into_iter()
                .flatten()
                .find(|held| held.record.version == u64::from(n)),
        }
    }
}

#[derive(Debug, Default)]
struct Names {
    /// The generation the names are right at; `None` before the first whole read.
    generation: Option<FeedMark>,
    names: AHashMap<TemplateName, Arc<Entry>>,
    bytes: usize,
    /// The names this replica wrote, each with the mark of its last write, until the catalog is
    /// at that mark.
    written: AHashMap<TemplateName, u64>,
    /// Whether a name was left out for want of room.
    full: bool,
}

impl Names {
    fn put(&mut self, name: TemplateName, entry: Entry, bounds: (usize, usize)) {
        let was = self.names.get(&name).map_or(0, |held| held.bytes);
        let bytes = self.bytes - was + entry.bytes;
        let names = self.names.len() + usize::from(was == 0);
        if names > bounds.0 || bytes > bounds.1 {
            // Not the older state of it either: that would be wrong for as long as it is held.
            if self.names.remove(&name).is_some() {
                self.bytes -= was;
            }
            if !std::mem::replace(&mut self.full, true) {
                tracing::error!(
                    names = self.names.len(),
                    bytes = self.bytes,
                    "the template catalog is full: a create of a name it does not hold asks the store"
                );
            }
            return;
        }
        self.bytes = bytes;
        self.names.insert(name, Arc::new(entry));
    }

    /// No name of `names` is answered before the catalog is at `mark`.
    fn wait_for(&mut self, names: impl IntoIterator<Item = TemplateName>, mark: u64) {
        if self.at_least(mark) {
            return;
        }
        for name in names {
            let last = self.written.entry(name).or_default();
            *last = (*last).max(mark);
        }
    }

    /// Whether the names are right at `revision` of the history they are of.
    fn at_least(&self, revision: u64) -> bool {
        self.generation
            .as_ref()
            .is_some_and(|held| held.revision >= revision)
    }

    /// The names are right at `generation`. What this replica wrote in another history is over
    /// with it.
    fn reached(&mut self, generation: FeedMark) {
        let same = self
            .generation
            .as_ref()
            .is_none_or(|held| held.epoch == generation.epoch);
        self.written
            .retain(|_, mark| same && *mark > generation.revision);
        self.generation = Some(generation);
        REPLICA_METRICS
            .template_catalog_names
            .set(i64::try_from(self.names.len()).unwrap_or(i64::MAX));
        REPLICA_METRICS
            .template_catalog_bytes
            .set(i64::try_from(self.bytes).unwrap_or(i64::MAX));
    }
}

/// The template catalog of a replica.
#[derive(Debug)]
pub struct TemplateCatalog {
    names: RwLock<Names>,
    /// The highest generation this replica has heard of.
    known: watch::Sender<FeedMark>,
    /// The highest generation a write of this replica reached, which the others do not know yet.
    own: watch::Sender<FeedMark>,
    bounds: (usize, usize),
}

/// Raises `known` to `generation`, never back within one history; the first word of another
/// history replaces it. Whether it is news.
pub(crate) fn raise(known: &watch::Sender<FeedMark>, generation: FeedMark) -> bool {
    known.send_if_modified(|known| {
        let news = generation.epoch != known.epoch || generation.revision > known.revision;
        if news {
            *known = generation;
        }
        news
    })
}

/// The first line of a file of the catalog; an entry a line follows.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    format: u32,
    epoch: String,
    generation: u64,
    body_sha256: String,
}

impl TemplateCatalog {
    /// An empty catalog that hears of generations through `known`.
    pub fn new(known: watch::Sender<FeedMark>) -> Self {
        Self::bounded(known, NAMES_MAX, BYTES_MAX)
    }

    /// An empty catalog of at most `names` names and `bytes` bytes.
    fn bounded(known: watch::Sender<FeedMark>, names: usize, bytes: usize) -> Self {
        TemplateCatalog {
            names: RwLock::default(),
            known,
            own: watch::Sender::default(),
            bounds: (names, bytes),
        }
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, Names> {
        self.names.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self) -> std::sync::RwLockWriteGuard<'_, Names> {
        self.names.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// The highest generation this replica has heard of. An answer read under it is right until a
    /// higher one is known.
    pub fn known(&self) -> FeedMark {
        self.known.borrow().clone()
    }

    /// The generation the catalog is at; `None` before the first whole read.
    pub fn generation(&self) -> Option<FeedMark> {
        self.read().generation.clone()
    }

    /// A write of this replica reached `revision` of the store's history.
    fn learn(&self, revision: u64) {
        let mark = FeedMark::new(self.known().epoch, revision);
        raise(&self.known, mark.clone());
        // Before the first word of the store the replica cannot name its history.
        if mark.known_epoch().is_some() {
            raise(&self.own, mark);
        }
    }

    /// Another replica said that the store reached `mark`; whether it is news. A mark of another
    /// history than the known one is none: the store's own answer alone changes the history.
    pub fn hear(&self, mark: FeedMark) -> bool {
        let known = self.known();
        if known.known_epoch().is_some_and(|epoch| epoch != mark.epoch) {
            return false;
        }
        raise(&self.known, mark)
    }

    /// Tells the other replicas of this one's writes through `derived`, and hears of theirs, so
    /// that a write shows everywhere before the next poll of the store. It never ends, and what is
    /// lost on the way is found by that poll.
    pub async fn exchange(&self, derived: &Derived) {
        tokio::join!(self.announce(derived), self.follow_announcements(derived));
    }

    async fn announce(&self, derived: &Derived) {
        let mut own = self.own.subscribe();
        // The sender is this catalog's own.
        while own.changed().await.is_ok() {
            let mark = own.borrow_and_update().clone();
            let event = match derived
                .announce_generation(&mark.epoch, mark.revision)
                .await
            {
                Ok(true) => AnnouncementLabel::Announced,
                Ok(false) => continue,
                Err(error) => {
                    tracing::debug!(error = %error, "a template generation was not announced");
                    AnnouncementLabel::Lost
                }
            };
            REPLICA_METRICS
                .template_announcements_total
                .with(event)
                .inc();
        }
    }

    async fn follow_announcements(&self, derived: &Derived) {
        let mut pause = PAUSES.0;
        loop {
            let subscribed = tokio::time::Instant::now();
            let ended = derived
                .hear_generations(&|mark| {
                    if FeedMark::parse(mark).is_some_and(|mark| self.hear(mark)) {
                        REPLICA_METRICS
                            .template_announcements_total
                            .with(AnnouncementLabel::Heard)
                            .inc();
                    }
                })
                .await;
            tracing::debug!(?ended, "the announced template generations are not heard");
            pause = match subscribed.elapsed() > PAUSES.1 {
                true => PAUSES.0,
                false => (pause * 2).min(PAUSES.1),
            };
            tokio::time::sleep(pause).await;
        }
    }

    /// This replica wrote `name`, and the store marked it with `mark`: no answer from before the
    /// write is given again.
    pub fn wrote(&self, name: &TemplateName, mark: u64) {
        self.change().wait_for([name.clone()], mark);
        self.learn(mark);
    }

    /// This replica changed the artifact `id`, and the store marked with `mark` the names of the
    /// versions that are it or record it.
    pub fn wrote_artifact(&self, id: &str, mark: u64) {
        let names = {
            let names = self.read();
            let named = names.names.iter().filter(|(_, entry)| entry.names(id));
            named.map(|(name, _)| name.clone()).collect::<Vec<_>>()
        };
        self.change().wait_for(names, mark);
        self.learn(mark);
    }

    /// The store answered `operation`: whoever hears from this replica that a build is complete
    /// gets no answer from before the build made its version startable.
    pub fn heard_of(&self, operation: &InternalOperationView) {
        if let Some(write) = &operation.template_write
            && let Ok(owner) = TenantId::parse(&write.owner)
            && let Ok(name) = TemplateName::new(owner, &write.name)
        {
            self.wrote(&name, write.mark);
        }
    }

    /// The version of `name` that `reader` asks for, where the catalog can say what the store
    /// would.
    pub fn resolve(
        &self,
        reader: TenantId,
        name: &TemplateName,
        wanted: Wanted,
    ) -> Option<Arc<StoreTemplateRecord>> {
        let names = self.read();
        if names.written.contains_key(name) {
            return None;
        }
        names.names.get(name)?.version(wanted)?.for_reader(reader)
    }

    /// The version a startup restore takes of each name that has one.
    pub fn prepared(&self) -> Vec<Arc<StoreTemplateRecord>> {
        let names = self.read();
        let prepared = names
            .names
            .values()
            .filter_map(|entry| entry.version(Wanted::Ready));
        prepared.map(|held| Arc::clone(&held.record)).collect()
    }

    /// Installs a whole read that began at `generation`, unless what is held is newer: a slow read
    /// must not take back what a later read of the changes brought.
    fn install(&self, generation: &FeedMark, entries: Vec<TemplateCatalogEntry>) {
        let mut whole = Names::default();
        for (name, entry) in entries.into_iter().filter_map(Entry::of) {
            whole.put(name, entry, self.bounds);
        }
        let mut names = self.change();
        let held = names.generation.as_ref();
        if held.is_some_and(|held| held.passed(generation)) {
            return;
        }
        whole.written = std::mem::take(&mut names.written);
        whole.generation = names.generation.take();
        *names = whole;
        names.reached(generation.clone());
        drop(names);
        raise(&self.known, generation.clone());
    }

    /// Applies the changes since what is held: each entry replaces its name whole. A name never
    /// leaves the feed, since the latest version of a name cannot be deleted.
    fn apply(&self, generation: &FeedMark, entries: Vec<TemplateCatalogEntry>) {
        let mut names = self.change();
        let follows = names
            .generation
            .as_ref()
            .is_some_and(|held| held.epoch == generation.epoch && !held.passed(generation));
        if !follows {
            return;
        }
        for (name, entry) in entries.into_iter().filter_map(Entry::of) {
            names.put(name, entry, self.bounds);
        }
        names.reached(generation.clone());
        drop(names);
        raise(&self.known, generation.clone());
    }

    /// Reads what the store has beyond what is held: the changes, or the catalog whole where
    /// nothing is held, the changes were too many for one answer, or the store's history is
    /// another one than that of what is held.
    pub async fn catch_up(&self, store: &StoreClient) -> Result<()> {
        let path = InternalPath::new("/internal/v1/template-catalog");
        if let Some(held) = self.generation() {
            let path = InternalPath::new("/internal/v1/template-catalog/changes")
                .query_opt("epoch", held.known_epoch())
                .query("generation", held.revision);
            let (_, changes): (_, TemplateCatalogChanges) =
                store.call(Method::GET, &path, None).await?;
            if changes.complete && !changes.reset {
                let reached = FeedMark::new(changes.epoch, changes.generation);
                self.apply(&reached, changes.entries);
                return Ok(());
            }
        }
        // The first page's generation is the safe one: a name written between two pages has a
        // higher mark, so the next read of the changes brings it again.
        let mut began: Option<FeedMark> = None;
        let mut after: Option<String> = None;
        let mut entries = Vec::new();
        loop {
            let mut path = path.clone().query("limit", PAGE);
            if let Some(after) = &after {
                path = path.query("after", after);
            }
            let (_, page): (_, TemplateCatalogPage) = store.call(Method::GET, &path, None).await?;
            let at = FeedMark::new(page.epoch, page.generation);
            if at.epoch != began.get_or_insert(at.clone()).epoch {
                // The store's history changed between two pages: they do not add up to one state.
                return Ok(());
            }
            entries.extend(page.entries);
            match page.next {
                Some(next) if after.as_ref() != Some(&next) => after = Some(next),
                _ => break,
            }
        }
        self.install(&began.unwrap_or_default(), entries);
        Ok(())
    }

    /// Keeps the catalog current. It never ends.
    pub async fn follow(&self, store: &StoreClient) {
        let mut known = self.known.subscribe();
        let mut failed = PAUSES.0;
        let mut held_back = HELD_BACK.0;
        loop {
            let behind = {
                let known = known.borrow_and_update().clone();
                self.generation().is_none_or(|held| !held.passed(&known))
            };
            if !behind {
                (failed, held_back) = (PAUSES.0, HELD_BACK.0);
                // The sender is this catalog's own.
                let _ = known.changed().await;
                continue;
            }
            let before = self.generation();
            match self.catch_up(store).await {
                Ok(()) if self.generation() != before => {
                    (failed, held_back) = (PAUSES.0, HELD_BACK.0);
                }
                Ok(()) => {
                    tokio::time::sleep(held_back).await;
                    held_back = (held_back * 2).min(HELD_BACK.1);
                }
                Err(error) => {
                    tracing::info!(error = %error, held = ?before, "the template catalog waits for the store");
                    // The next news says that the store answers again.
                    let _ = tokio::time::timeout(failed, known.changed()).await;
                    failed = (failed * 2).min(PAUSES.1);
                }
            }
        }
    }

    /// Writes the catalog to `path` where it is at another generation than `written`, that of the
    /// file; the generation of the file then.
    pub fn keep(&self, path: &Path, written: Option<FeedMark>) -> Result<Option<FeedMark>> {
        let (generation, entries) = {
            let names = self.read();
            if names.generation == written {
                return Ok(written);
            }
            let held = names.names.values().cloned().collect();
            (names.generation.clone(), held)
        };
        let encoded = |error| ApiError::Encode {
            what: "template catalog",
            error,
            location: snafu::location!(),
        };
        let entries: Vec<Arc<Entry>> = entries;
        let mut body = Vec::new();
        for entry in &entries {
            serde_json::to_writer(&mut body, entry.as_ref()).map_err(encoded)?;
            body.push(b'\n');
        }
        let mark = generation.clone().unwrap_or_default();
        let header = Header {
            format: FORMAT,
            epoch: mark.epoch,
            generation: mark.revision,
            body_sha256: boot::hex_sha256(&body),
        };
        let header = serde_json::to_vec(&header).map_err(encoded)?;
        boot::replace_file(path, &header, &body)?;
        Ok(generation)
    }

    /// Installs the catalog a file holds, for a replica that starts while the store is away; its
    /// generation, and `None` where there is no file. A caller goes on without it: what a file
    /// does not give is read from the store.
    pub fn restore(&self, path: &Path) -> Result<Option<FeedMark>> {
        let refuse = |why: String| {
            ApiError::config(format!("the template catalog {}: {why}", path.display()))
        };
        let Some(bytes) = boot::read_own_file(path, "the template catalog", FILE_MAX)? else {
            return Ok(None);
        };
        let mut lines = bytes.splitn(2, |byte| *byte == b'\n');
        let (header, body) = (
            lines.next().unwrap_or_default(),
            lines.next().unwrap_or_default(),
        );
        let header: Header = serde_json::from_slice(header)
            .map_err(|e| refuse(format!("its header does not read: {e}")))?;
        if header.format != FORMAT || header.body_sha256 != boot::hex_sha256(body) {
            return Err(refuse(
                "it has another format, or it was cut or changed".to_owned(),
            ));
        }
        let entries = body
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(serde_json::from_slice)
            .collect::<std::result::Result<_, _>>()
            .map_err(|e| refuse(format!("an entry does not read: {e}")))?;
        let generation = FeedMark::new(header.epoch, header.generation);
        self.install(&generation, entries);
        Ok(Some(generation))
    }
}

#[cfg(test)]
#[path = "template_catalog.test.rs"]
mod tests;

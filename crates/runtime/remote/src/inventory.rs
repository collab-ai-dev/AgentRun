//! The discovery records this process states for the control process: its provider inventory
//! and its interests, as node-local files under the run directory.
//!
//! - **The inventory** names each held manifest any of whose objects is complete in one of the
//!   node's object directories, with the provider's room to serve and whether it drains. It names
//!   the publication roots and the chain documents the provider serves too, and the manifest each
//!   root binds its artifact to. A statement names at most 1,024 of each and says where more are
//!   held; the next one names others of them. The roots are looked for with the manifests; the
//!   documents every 10 s in a task of their own, since their directories hold every object as
//!   well. Neither look goes through directories that did not change since the last one, for a
//!   minute at most. It is stated 200 ms after a change, at most every 2 s, and every 30 s with no change;
//!   each statement is valid for 120 s. A node that serves no peer states none.
//! - **The interests** are the digests read without a hint, or with one that ends soon, at most
//!   64, written whenever they change and at once when a digest is new.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use agentrun_artifact_format::{
    DiskChainDocument, MemoryChainDocument, ObjectName, PublicationRoot, root_name,
};
use agentrun_identity::{ArtifactId, ObjectDigest};
use agentrun_node_channel::records::discovery::{
    INTERESTS_RECORD, INVENTORY_RECORD, Interest, InterestsRecord, MAX_INTERESTS,
    MAX_INVENTORY_MANIFESTS, MAX_INVENTORY_VALID_SECS, ProviderInventoryRecord,
};
use agentrun_remote_reads::{Engine, InterestKind, InventoryClock};
use sha2::{Digest as _, Sha256};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::held_dirs::HeldDirs;
use crate::metrics::METRICS;
use crate::peer::admission::ProviderAdmission;
use crate::service::RemoteService;

/// How often the records are looked at.
pub const TICK: Duration = Duration::from_millis(200);

/// How often the held manifests' objects are looked for.
pub const SAMPLE_EVERY: Duration = Duration::from_secs(1);

/// How long the record of the interests waits for more of them once a digest is noticed.
pub const NOTICED_SETTLE: Duration = Duration::from_millis(20);

/// How often what is known of other nodes is looked through for what ended.
pub const EXPIRE_EVERY: Duration = Duration::from_secs(10);

/// How long a look at directories that did not change is taken for a look now.
pub const LOOK_AGAIN: Duration = Duration::from_secs(60);

/// How long after a directory changed a further change may leave its time as it is: a file system
/// takes the time of a change from a clock that ticks.
const TIME_SETTLES: Duration = Duration::from_secs(2);

/// How often the held chain documents are looked for.
pub const DOCUMENTS_EVERY: Duration = Duration::from_secs(10);

/// Directories as a look found them: which each is, and when a name in it last came or went. An object
/// is complete once its file has its name, so a look at the same directories finds the same.
#[derive(Debug, Default)]
pub struct Seen {
    dirs: Vec<Option<(u64, u64, SystemTime)>>,
    /// When they were read, by the clock of the times and by one that only runs on.
    at: Option<(SystemTime, Instant)>,
}

impl Seen {
    /// `dirs` as they are now. Blocking: one `stat` each.
    pub fn now(dirs: &[PathBuf]) -> Self {
        let of = |dir: &PathBuf| {
            let meta = std::fs::metadata(dir).ok()?;
            Some((meta.dev(), meta.ino(), meta.modified().ok()?))
        };
        Seen {
            at: Some((SystemTime::now(), Instant::now())),
            dirs: dirs.iter().map(of).collect(),
        }
    }

    /// Whether a look made as this was read would find the same now, as `now` was read.
    pub fn says_the_same(&self, now: &Seen) -> bool {
        let (Some((at, since)), Some((_, later))) = (self.at, now.at) else {
            return false;
        };
        let is_settled = |dir: &Option<(u64, u64, SystemTime)>| {
            dir.is_none_or(|(_, _, changed)| {
                at.duration_since(changed)
                    .is_ok_and(|past| past >= TIME_SETTLES)
            })
        };
        later.saturating_duration_since(since) < LOOK_AGAIN
            && self.dirs == now.dirs
            && self.dirs.iter().all(is_settled)
    }
}

/// The publication roots a look found, each with the artifact and the manifest it binds.
pub type HeldRoots = BTreeMap<ObjectDigest, (ArtifactId, ObjectDigest)>;

/// What the looks at the directories of roots read, kept between looks: a file named by its content
/// never changes, so each is read once while it stays. None for a file that is no root.
#[derive(Debug, Default)]
pub struct RootLooks(BTreeMap<ObjectDigest, Option<(ArtifactId, ObjectDigest)>>);

impl RootLooks {
    /// Looks in `dirs` for publication roots, each a file named by its digest that hashes to its
    /// name. What a look no longer finds is forgotten. Blocking.
    pub fn look(&mut self, dirs: &[PathBuf]) -> HeldRoots {
        let found = named_files(dirs);
        self.0.retain(|digest, _| found.contains_key(digest));
        for (digest, path) in &found {
            self.0.entry(*digest).or_insert_with(|| {
                let bytes = std::fs::read(path).ok()?;
                if root_name(&bytes) != *digest {
                    return None;
                }
                let decoded = PublicationRoot::decode(&bytes).ok()?;
                let root = decoded.root();
                Some((
                    root.artifact_id,
                    ObjectDigest::of_bytes(root.manifest.bytes()),
                ))
            });
        }
        (self.0.iter())
            .filter_map(|(digest, bound)| Some((*digest, (*bound)?)))
            .collect()
    }
}

/// What the looks at the directories of chain documents read, kept between looks as
/// [`RootLooks`] keeps it: whether each file is a chain document.
#[derive(Debug, Default)]
pub struct DocumentLooks {
    read: BTreeMap<ObjectDigest, bool>,
    /// The bytes read of files, for the test of what a look costs.
    bytes_read: u64,
}

impl DocumentLooks {
    /// Looks in `dirs`, which hold every object as well, for chain documents: files named by their
    /// digest that hash to it and decode as one. Of a file that does not start as a document does
    /// only the first bytes are read. Blocking.
    pub fn look(&mut self, dirs: &[PathBuf]) -> Vec<ObjectDigest> {
        let found = named_files(dirs);
        self.read.retain(|digest, _| found.contains_key(digest));
        for (digest, path) in &found {
            if !self.read.contains_key(digest) {
                let is_one = self.is_document(path, digest);
                self.read.insert(*digest, is_one);
            }
        }
        (self.read.iter())
            .filter(|(_, document)| **document)
            .map(|(digest, _)| *digest)
            .collect()
    }

    fn is_document(&mut self, path: &Path, digest: &ObjectDigest) -> bool {
        let mut bytes = Vec::new();
        let read = File::open(path).and_then(|mut file| {
            if file.metadata()?.len() > crate::peer::provider::MAX_DOCUMENT_BYTES {
                return Ok(());
            }
            (&mut file)
                .take(DOCUMENT_START.len() as u64)
                .read_to_end(&mut bytes)?;
            if bytes == DOCUMENT_START {
                file.read_to_end(&mut bytes)?;
            }
            Ok(())
        });
        self.bytes_read += bytes.len() as u64;
        if read.is_err() || !bytes.starts_with(DOCUMENT_START) {
            return false;
        }
        let hashed: [u8; 32] = Sha256::digest(&bytes).into();
        hashed == *digest.as_bytes()
            && (DiskChainDocument::decode(&bytes).is_ok()
                || MemoryChainDocument::decode(&bytes).is_ok())
    }

    /// The bytes the looks read of files.
    pub fn bytes_read(&self) -> u64 {
        self.bytes_read
    }
}

/// How the canonical text of a chain document starts.
const DOCUMENT_START: &[u8] = b"{\"major\":";

/// The entries of `held` that statement number `turn` names: all of them, or 1,024 from a place
/// that moves on by half of them with each statement, so each is named again and again.
fn cut<T: Clone>(held: &[T], turn: u64) -> Vec<T> {
    if held.len() <= MAX_INVENTORY_MANIFESTS {
        return held.to_vec();
    }
    let step = MAX_INVENTORY_MANIFESTS / 2;
    let turn = usize::try_from(turn % held.len() as u64).unwrap_or(0);
    let from = turn * step % held.len();
    held.iter()
        .cycle()
        .skip(from)
        .take(MAX_INVENTORY_MANIFESTS)
        .cloned()
        .collect()
}

/// Every file of `dirs` named by a digest, with its path; the first directory's where two name
/// the same digest.
fn named_files(dirs: &[PathBuf]) -> BTreeMap<ObjectDigest, PathBuf> {
    let mut found = BTreeMap::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(digest) = name
                .to_str()
                .and_then(|name| ObjectDigest::parse(name).ok())
            else {
                continue;
            };
            if entry.file_type().is_ok_and(|kind| kind.is_file()) {
                found.entry(digest).or_insert_with(|| entry.path());
            }
        }
    }
    found
}

/// The manifests of `entries` any of whose objects is complete in one of `dirs`, in digest order.
pub fn held_complete(
    entries: &[(ObjectDigest, Vec<ObjectDigest>)],
    dirs: &[PathBuf],
) -> Vec<ObjectDigest> {
    let complete = |object: &ObjectDigest| {
        let name = ObjectName::Content(*object).to_string();
        dirs.iter()
            .any(|dir| std::fs::symlink_metadata(dir.join(&name)).is_ok_and(|meta| meta.is_file()))
    };
    let mut held: Vec<ObjectDigest> = entries
        .iter()
        .filter(|(_, objects)| objects.iter().any(complete))
        .map(|(manifest, _)| *manifest)
        .collect();
    held.sort();
    held
}

/// All that the node holds for its peers, of which a statement names its part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Held {
    manifests: Vec<ObjectDigest>,
    roots: Vec<(ObjectDigest, (ArtifactId, ObjectDigest))>,
    documents: Vec<ObjectDigest>,
    draining: bool,
}

/// What statement number `turn` of `held` names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Statement {
    manifests: Vec<ObjectDigest>,
    roots: Vec<ObjectDigest>,
    documents: Vec<ObjectDigest>,
    /// The manifest each named root binds its artifact to; the first named one's where two roots
    /// of one artifact differ.
    bindings: BTreeMap<ArtifactId, ObjectDigest>,
    /// More is held than is named.
    truncated: bool,
}

impl Held {
    fn statement(&self, turn: u64) -> Statement {
        let roots = cut(&self.roots, turn);
        let mut bindings = BTreeMap::new();
        for (_, (artifact, manifest)) in &roots {
            bindings.entry(*artifact).or_insert(*manifest);
        }
        let most = (self.manifests.len())
            .max(self.roots.len())
            .max(self.documents.len());
        Statement {
            manifests: cut(&self.manifests, turn),
            roots: roots.into_iter().map(|(digest, _)| digest).collect(),
            documents: cut(&self.documents, turn),
            bindings,
            truncated: most > MAX_INVENTORY_MANIFESTS,
        }
    }
}

/// The parts the records are read from.
#[derive(Clone, Debug)]
pub struct InventoryParts {
    pub service: Arc<RemoteService>,
    pub engine: Option<Arc<Engine>>,
    /// The provider's admission; none where the node serves no peer.
    pub admission: Option<ProviderAdmission>,
    /// The directories the provider serves from.
    pub held: HeldDirs,
    pub run_dir: PathBuf,
    /// This incarnation: its start, in Unix milliseconds.
    pub generation: u64,
}

/// The looks for chain documents, each in a task of its own: the first one reads the start of every
/// object of the node's stores, and neither the interests nor the first statement wait for it.
#[derive(Debug, Default)]
struct DocumentsLooked {
    looks: Option<(DocumentLooks, Seen)>,
    running: Option<tokio::task::JoinHandle<LookedForDocuments>>,
    looked_at: Option<Instant>,
    found: Vec<ObjectDigest>,
}

/// What a look for documents leaves: what it read, the directories as it found them, and the
/// documents, none where the directories had not changed.
type LookedForDocuments = ((DocumentLooks, Seen), Option<Vec<ObjectDigest>>);

impl DocumentsLooked {
    /// Takes what a look that ended found, and starts the next one where it is due.
    async fn go_on(&mut self, dirs: &[PathBuf], now: Instant) {
        if let Some(ended) = self.running.take_if(|look| look.is_finished()) {
            // A look that panicked starts again from nothing at the next one.
            if let Ok((looks, found)) = ended.await {
                self.looks = Some(looks);
                self.found = found.unwrap_or_else(|| std::mem::take(&mut self.found));
            }
        }
        let due = self
            .looked_at
            .is_none_or(|at| now.saturating_duration_since(at) >= DOCUMENTS_EVERY);
        if due && self.running.is_none() {
            self.looked_at = Some(now);
            let (mut looks, seen) = self.looks.take().unwrap_or_default();
            let dirs = dirs.to_vec();
            self.running = Some(tokio::task::spawn_blocking(move || {
                let now = Seen::now(&dirs);
                if seen.says_the_same(&now) {
                    return ((looks, seen), None);
                }
                let found = looks.look(&dirs);
                ((looks, now), Some(found))
            }));
        }
    }
}

fn count_interests(counts: &agentrun_remote_reads::InterestCounts) {
    METRICS
        .peer_interests
        .set(i64::try_from(counts.tracked).unwrap_or(i64::MAX));
    for (counter, now) in [
        (&METRICS.peer_interests_dropped_total, counts.crowded_out),
        (
            &METRICS.peer_reads_without_tenant_total,
            counts.without_tenant,
        ),
    ] {
        counter.add(now.saturating_sub(counter.value()));
    }
}

/// States the records until `stop`.
pub async fn state(parts: InventoryParts, stop: CancellationToken) {
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut interests: Option<Vec<Interest>> = None;
    let mut clock = InventoryClock::new();
    let mut stated: Option<Held> = None;
    let mut sampled: Option<(Instant, Held)> = None;
    let mut roots = Some((RootLooks::default(), Seen::default()));
    // The index the last look at the manifests was made for.
    let mut looked_for = (0, 0);
    let mut documents = DocumentsLooked::default();
    let mut expired_at = Instant::now();
    let mut sequence = 0u64;
    let noticed = match &parts.engine {
        Some(engine) => engine.discovery().lock().noticed(),
        None => Arc::new(tokio::sync::Notify::new()),
    };
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            // A restore notes several digests at once: one record names them.
            () = noticed.notified() => tokio::time::sleep(NOTICED_SETTLE).await,
            () = stop.cancelled() => return,
        }
        let now = Instant::now();
        if now.saturating_duration_since(expired_at) >= EXPIRE_EVERY {
            expired_at = now;
            if let Some(engine) = &parts.engine {
                engine.discovery().lock().expire(now);
                engine.providers().expire(now);
            }
            if let Some(client) = parts.service.peer_client() {
                client.let_idle_go();
            }
        }
        if let Some(engine) = &parts.engine {
            let (interests_now, counts) = {
                let mut discovery = engine.discovery().lock();
                (discovery.interests(now), discovery.interest_counts())
            };
            count_interests(&counts);
            let noted: Vec<Interest> = interests_now
                .into_iter()
                .take(MAX_INTERESTS)
                .map(|interest| Interest {
                    digest: interest.digest,
                    publication_root: interest.kind == InterestKind::Root,
                    blob_document: interest.kind == InterestKind::Document,
                    blob: interest.blob,
                    tenant: interest.tenant,
                    artifact_id: interest.artifact,
                })
                .collect();
            if interests.as_ref() != Some(&noted) {
                let record = InterestsRecord {
                    interests: noted.clone(),
                };
                match write(&parts.run_dir.join(INTERESTS_RECORD), &record).await {
                    Ok(()) => interests = Some(noted),
                    Err(error) => tracing::debug!(%error, "the interests were not written"),
                }
            }
        }
        let Some(admission) = &parts.admission else {
            continue;
        };
        if sampled
            .as_ref()
            .is_none_or(|(at, _)| now.saturating_duration_since(*at) >= SAMPLE_EVERY)
        {
            let position = parts.service.held_position();
            let (dirs, root_dirs) = (parts.held.objects.clone(), parts.held.roots.clone());
            // A look that panicked starts again from nothing.
            let (mut looks, seen) = roots.take().unwrap_or_default();
            let is_same_index = sampled.is_some() && position == looked_for;
            let service = Arc::clone(&parts.service);
            let looked = tokio::task::spawn_blocking(move || {
                let now = Seen::now(&[dirs.as_slice(), &root_dirs].concat());
                if is_same_index && seen.says_the_same(&now) {
                    return ((looks, seen), None);
                }
                let manifests = held_complete(&service.held_entries(), &dirs);
                let found = looks.look(&root_dirs);
                ((looks, now), Some((manifests, found)))
            });
            let Ok((looks, found)) = looked.await else {
                continue;
            };
            roots = Some(looks);
            looked_for = position;
            let (manifests, found_roots) = match (found, &sampled) {
                (Some((manifests, found)), _) => (manifests, found.into_iter().collect()),
                (None, Some((_, held))) => (held.manifests.clone(), held.roots.clone()),
                (None, None) => continue,
            };
            documents.go_on(&parts.held.documents, now).await;
            let (_, _, draining) = admission.room();
            let sample = Held {
                manifests,
                roots: found_roots,
                documents: documents.found.clone(),
                draining,
            };
            if stated.as_ref() != Some(&sample) {
                clock.changed(now);
            }
            sampled = Some((now, sample));
        }
        if clock.due(now) > now {
            continue;
        }
        let Some((_, sample)) = &sampled else {
            continue;
        };
        let (read_permits, buffer_bytes, _) = admission.room();
        sequence += 1;
        let statement = sample.statement(sequence);
        let record = ProviderInventoryRecord {
            generation: parts.generation,
            sequence,
            manifests: statement.manifests,
            truncated: statement.truncated,
            roots: statement.roots,
            documents: statement.documents,
            bindings: statement.bindings,
            read_permits,
            buffer_bytes,
            draining: sample.draining,
            sampled_at_ms: unix_ms(),
            valid_for_secs: MAX_INVENTORY_VALID_SECS,
        };
        match write(&parts.run_dir.join(INVENTORY_RECORD), &record).await {
            Ok(()) => {
                clock.stated(now);
                stated = Some(sample.clone());
            }
            Err(error) => tracing::debug!(%error, "the provider inventory was not written"),
        }
    }
}

async fn write<T: serde::Serialize>(path: &Path, record: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec(record).map_err(|error| error.to_string())?;
    let path = path.to_owned();
    match tokio::task::spawn_blocking(move || crate::records::store_bytes(&path, &bytes)).await {
        Ok(stored) => stored.map_err(|error| error.to_string()),
        Err(error) => Err(error.to_string()),
    }
}

fn unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
#[path = "inventory.test.rs"]
mod tests;

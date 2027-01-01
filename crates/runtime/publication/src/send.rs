//! The `send` step: store every object the origin lacks as a new physical copy, then the root.
//!
//! 1. The laid-out manifest must be the one `encode` answered.
//! 2. The plan: the cell answers which names have a `present` copy (4,096 names a call); each
//!    other name gets a copy minted now, and so does each name of a lookup the cell did not
//!    answer (a new copy is always correct). The plan is kept before any upload, so a send resumed
//!    after a lost reply or a crash stores each object under the copy it chose first: a stat
//!    finds what an earlier attempt stored, and no second copy is made. A resumed send asks again
//!    for the copies it reuses, and replaces one the cell no longer holds `present`. A send whose
//!    root a commit refused, for copies a condemnation took meanwhile, plans once more: a new copy
//!    of the root and of each object named, whatever the refused plan chose, and the other copies
//!    as they are.
//!
//!    A layer the closure references is not in the publication store: its copy is the cell's
//!    answer and nothing else. No answer ends the step for a later try, and a layer the origin
//!    no longer holds ends it as [`PublicationError::Unreferenced`]: the closure is encoded again
//!    with its base in it. A root that named a layer without a copy would be accepted, and no
//!    other node could read it.
//! 3. Each new copy is stored, four objects at a time; a stopped multipart upload is kept in the
//!    outcome's `open` map for the next attempt to resume. The attempt that made the plan asks the
//!    origin for none of its copies first: nothing can stand under a name made a moment ago.
//! 4. The root, the commit, is stored last: a reader that finds it finds every object it names.
//!    The store keeps it where the node's range provider finds roots, for the node's peers.
//!
//! A handoff's send ([`hold_for_peers`]) stores nothing in the origin: the closure stays laid
//! out in the publication store, and the root, its copies minted and kept in the plan, is kept
//! for the peers alone. An object another publication stored in the origin keeps the copy the
//! order grants it: a peer serves only objects named by their content, so a target reads the
//! others from the origin, by the copy its root names.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::sync::Arc;

use agentrun_artifact_format::{
    ChainRef, CopyEntry, MAX_ROOT_BYTES, ObjectName, PublicationRoot, RawJson, Refusal, RootfsBase,
    SizedObject, root_name,
};
use agentrun_identity::{ArtifactId, ChainIdentity, ContentDigest, CopyId, ObjectDigest};
use agentrun_origin::{
    DurableLocation, OpenUpload, OriginError, PhysicalCopy, RootCopy, UploadOutcome,
};
use bytes::Bytes;
use snafu::{IntoError, ResultExt};
use tokio::task::JoinSet;

use crate::encode::{EncodedChain, EncodedPublication};
use crate::error::{
    FormatSnafu, GoneSnafu, IoSnafu, OriginSnafu, PublicationError, RefusedSnafu, Result,
    StoppedSnafu, TaskSnafu, TooLargeSnafu, UnansweredSnafu, UnreferencedSnafu,
};
use crate::journal::{SendPlan, StepJournal};
use crate::metrics::{METRICS, PublicationPhase};
use crate::phases::Phases;
use crate::record::{CopyRepair, SendOrder, SentCopy};
use crate::stop::Stop;
use crate::store::{PublicationStore, StoredObject};
use crate::target::{CopyRegistry, PRESENT_BATCH, PublicationOrigin};

/// Objects a send stores at once.
pub const OBJECTS_IN_FLIGHT: usize = 4;

/// What a send stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    /// The root's durable location.
    pub location: DurableLocation,
    /// Every copy the root binds.
    pub objects: Vec<SentCopy>,
    /// Bytes this attempt stored.
    pub sent_bytes: u64,
    /// Bytes found already present.
    pub present_bytes: u64,
}

/// A failed send, and the uploads it left open by key.
#[derive(Debug)]
pub struct SendFailed {
    /// Why it failed.
    pub error: PublicationError,
    /// The uploads to resume.
    pub open: BTreeMap<String, String>,
}

impl From<PublicationError> for SendFailed {
    fn from(error: PublicationError) -> Self {
        SendFailed {
            error,
            open: BTreeMap::new(),
        }
    }
}

/// What a send works with.
#[derive(Debug)]
pub struct SendContext<'a, O, R> {
    /// The publication store.
    pub store: &'a PublicationStore,
    /// The journal that keeps the send's plan.
    pub journal: &'a StepJournal,
    /// The durable origin.
    pub origin: &'a Arc<O>,
    /// The cell's record of present copies.
    pub registry: &'a R,
    /// The step's stop.
    pub stop: &'a Stop,
}

/// Runs the `send` step of `order`.
pub async fn send<O: PublicationOrigin, R: CopyRegistry>(
    ctx: &SendContext<'_, O, R>,
    order: &SendOrder,
) -> std::result::Result<Sent, SendFailed> {
    let artifact = order.artifact_id;
    ctx.origin.configured().context(OriginSnafu {
        what: "a publication",
    })?;
    let Some(encoded) = EncodedPublication::read(ctx.store, &artifact)? else {
        return Err(GoneSnafu {
            what: format!("the laid-out publication of {artifact}"),
        }
        .build()
        .into());
    };
    if encoded.manifest_digest != order.manifest_digest {
        return Err(RefusedSnafu {
            reason: format!(
                "the laid-out manifest is {}, not the {} encode answered",
                encoded.manifest_digest, order.manifest_digest
            ),
        }
        .build()
        .into());
    }
    let objects = encoded.objects();
    if let Some(missing) = objects.iter().find(|o| !ctx.store.holds(&o.name, o.size)) {
        return Err(GoneSnafu {
            what: format!("{} in the publication store", missing.name),
        }
        .build()
        .into());
    }
    let mut phases = Phases::begin();
    let bound = Bound::of(ctx.store, objects, encoded.referenced());
    let (plan, minted) = plan(ctx, &artifact, order, &bound).await?;
    phases.ended(PublicationPhase::Plan);
    let stored = ctx.journal.sent(&artifact)?;
    let (sent_bytes, mut present_bytes) =
        upload(ctx, &artifact, order, &plan, minted, &stored).await?;
    phases.ended(PublicationPhase::Objects);
    present_bytes += plan
        .copies
        .iter()
        .filter(|c| !c.new)
        .map(|c| c.size)
        .sum::<u64>();
    ctx.stop.check()?;
    let root = build_root(ctx.store, &encoded, &plan)?;
    let root_copy = RootCopy {
        root: root_name(&root),
        copy: plan.root_copy,
    };
    let length = root.len() as u64;
    let root = Bytes::from(root);
    let outcome = ctx
        .origin
        .store_root(root_copy, root.clone(), minted)
        .await
        .context(OriginSnafu {
            what: root_copy.key(),
        })?;
    // The node's peers read the root from it; one it could not keep they read from the origin.
    if let Err(error) = ctx.store.keep_root(&artifact, &root) {
        tracing::warn!(%error, %artifact, "the root is not kept for the node's peers");
    }
    let (sent_bytes, present_bytes) = match outcome {
        UploadOutcome::Stored => (sent_bytes + length, present_bytes),
        UploadOutcome::AlreadyPresent => (sent_bytes, present_bytes + length),
    };
    METRICS.roots_total.inc();
    phases.ended(PublicationPhase::Root);
    tracing::info!(%artifact, objects = plan.copies.len(), sent_bytes, present_bytes, total_ms = phases.total_ms(), %phases, "a publication is stored");
    let location = DurableLocation::new(ctx.origin.id(), root_copy).context(OriginSnafu {
        what: "the root's location",
    })?;
    Ok(Sent {
        location,
        objects: plan.copies,
        sent_bytes,
        present_bytes,
    })
}

/// The `send` step of a handoff: no byte goes to the origin. The closure the encode laid out
/// stays in the publication store, and the canonical root (each object's copy as the order grants
/// it, else minted once and kept in the plan, so a step sent again answers the same root) is kept
/// where the node's range provider reads roots. Answers the root's name and every copy it binds: what the export
/// holds in the store.
pub fn hold_for_peers(
    store: &PublicationStore,
    journal: &StepJournal,
    order: &SendOrder,
) -> Result<(agentrun_identity::ObjectDigest, Vec<SentCopy>)> {
    let artifact = order.artifact_id;
    let Some(encoded) = EncodedPublication::read(store, &artifact)? else {
        return GoneSnafu {
            what: format!("the laid-out publication of {artifact}"),
        }
        .fail();
    };
    if encoded.manifest_digest != order.manifest_digest {
        return RefusedSnafu {
            reason: format!(
                "the laid-out manifest is {}, not the {} encode answered",
                encoded.manifest_digest, order.manifest_digest
            ),
        }
        .fail();
    }
    let objects = encoded.objects();
    if let Some(missing) = objects.iter().find(|o| !store.holds(&o.name, o.size)) {
        return GoneSnafu {
            what: format!("{} in the publication store", missing.name),
        }
        .fail();
    }
    let referenced = encoded.referenced();
    let granted: BTreeMap<ObjectName, CopyId> = order
        .granted
        .iter()
        .map(|granted| (granted.name, granted.copy))
        .collect();
    // No peer serves what this node does not hold: the target reads it by its copy.
    let lost: Vec<ObjectName> = (referenced.iter().map(|object| object.name))
        .filter(|name| !granted.contains_key(name))
        .collect();
    if !lost.is_empty() {
        return UnreferencedSnafu { names: lost }.fail();
    }
    // A peer serves an object only by its digest: one named otherwise reaches a target from the
    // origin alone, so a root that names no copy there would commit a guest nobody can read.
    if let Some(unread) = objects
        .iter()
        .find(|object| object.name.content().is_none() && !granted.contains_key(&object.name))
    {
        return RefusedSnafu {
            reason: format!(
                "no peer serves {} by its content and no copy of it is known at the origin",
                unread.name
            ),
        }
        .fail();
    }
    let bound: Vec<&StoredObject> = objects.iter().chain(&referenced).collect();
    let names: BTreeSet<ObjectName> = bound.iter().map(|o| o.name).collect();
    let plan = match journal.read_plan(&artifact)? {
        Some(kept)
            if kept.manifest_digest == order.manifest_digest
                && kept.copies.iter().map(|c| c.name).collect::<BTreeSet<_>>() == names =>
        {
            kept
        }
        _ => {
            let mut copies: Vec<SentCopy> = bound
                .iter()
                .map(|object| {
                    let granted = granted.get(&object.name).copied();
                    SentCopy {
                        name: object.name,
                        copy: granted.unwrap_or_else(CopyId::new_v7),
                        size: object.size,
                        new: granted.is_none(),
                    }
                })
                .collect();
            copies.sort_by_key(|a| a.name);
            let plan = SendPlan {
                manifest_digest: order.manifest_digest,
                root_copy: CopyId::new_v7(),
                copies,
            };
            journal.write_plan(&artifact, &plan, true)?;
            plan
        }
    };
    let root = build_root(store, &encoded, &plan)?;
    let kept = store.keep_root(&artifact, &root)?;
    Ok((kept, plan.copies))
}

/// What the root of a send binds a copy of.
struct Bound {
    /// Each object once, with whether the publication store holds it: a send stores a new copy of
    /// one that it holds, and reads no other.
    objects: Vec<(StoredObject, bool)>,
}

impl Bound {
    /// `stored`, which the store holds, then `referenced`, of which it may hold any.
    fn of(
        store: &PublicationStore,
        stored: Vec<StoredObject>,
        referenced: Vec<StoredObject>,
    ) -> Self {
        let stored = stored.into_iter().map(|object| (object, true));
        let referenced = referenced.into_iter().map(|object| {
            let held = store.holds(&object.name, object.size);
            (object, held)
        });
        Bound {
            objects: stored.chain(referenced).collect(),
        }
    }

    fn names(&self) -> BTreeSet<ObjectName> {
        self.objects.iter().map(|(object, _)| object.name).collect()
    }

    fn holds(&self, name: &ObjectName) -> bool {
        (self.objects.iter()).any(|(object, held)| *held && object.name == *name)
    }
}

/// What the cell said of an object's copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Copies {
    /// The origin holds this one.
    Present(CopyId),
    /// It holds none.
    Absent,
    /// The cell did not say.
    Unanswered,
}

/// The copy of each of `asked` as the cell answers now: what it holds present, else a new one of
/// an object the store holds, as after a lookup that was not answered. A layer the store does not
/// hold has the cell's copy or the step ends. A copy of `refused`, which a commit was refused for,
/// is none to bind: the answer is older than that commit, or its tenant may not name the copy.
async fn settle_copies<'c, O: PublicationOrigin, R: CopyRegistry>(
    ctx: &SendContext<'_, O, R>,
    bound: &Bound,
    refused: &BTreeSet<(ObjectName, CopyId)>,
    asked: impl IntoIterator<Item = &'c mut SentCopy>,
) -> Result<bool> {
    let asked: Vec<&mut SentCopy> = asked.into_iter().collect();
    let names: Vec<ObjectName> = asked.iter().map(|copy| copy.name).collect();
    let answers = present(ctx, &names).await?;
    let (mut changed, mut lost, mut unanswered) = (false, Vec::new(), 0usize);
    for copy in asked {
        let answer = match answers.get(&copy.name).copied() {
            Some(Copies::Present(present)) if refused.contains(&(copy.name, present)) => {
                Copies::Absent
            }
            answer => answer.unwrap_or(Copies::Unanswered),
        };
        let settled = match answer {
            Copies::Present(present) => (present, false),
            _ if bound.holds(&copy.name) => (CopyId::new_v7(), true),
            Copies::Absent => {
                lost.push(copy.name);
                continue;
            }
            Copies::Unanswered => {
                unanswered += 1;
                continue;
            }
        };
        if settled != (copy.copy, copy.new) {
            (copy.copy, copy.new) = settled;
            changed = true;
        }
    }
    if !lost.is_empty() {
        return UnreferencedSnafu { names: lost }.fail();
    }
    if unanswered > 0 {
        return UnansweredSnafu { names: unanswered }.fail();
    }
    Ok(changed)
}

/// The send's plan: the kept one where it publishes this manifest, its reused copies asked
/// again; else a new one, kept before any upload. With whether every new copy it names was minted
/// here and now, so that the origin can hold none of them.
async fn plan<O: PublicationOrigin, R: CopyRegistry>(
    ctx: &SendContext<'_, O, R>,
    artifact: &ArtifactId,
    order: &SendOrder,
    bound: &Bound,
) -> Result<(SendPlan, bool)> {
    let names = bound.names();
    let names_all =
        |copies: &[SentCopy]| copies.iter().map(|c| c.name).collect::<BTreeSet<_>>() == names;
    let repair = order.repair.as_ref().filter(|r| names_all(&r.copies));
    let refused = repair.map(|r| DurableLocation::parse(&r.location));
    let refused = refused.transpose().context(OriginSnafu {
        what: "a refused root's location",
    })?;
    let taken: BTreeSet<(ObjectName, CopyId)> = (repair.iter())
        .flat_map(|repair| {
            (repair.copies.iter())
                .filter(|copy| repair.stale.contains(&copy.name))
                .map(|copy| (copy.name, copy.copy))
        })
        .collect();
    let kept = ctx.journal.read_plan(artifact)?.filter(|kept| {
        kept.manifest_digest == order.manifest_digest
            && names_all(&kept.copies)
            && refused
                .as_ref()
                .is_none_or(|root| kept.root_copy != root.root().copy)
    });
    let fresh = kept.is_none();
    let kept = kept.or_else(|| repair.map(|repair| repaired(repair, order.manifest_digest)));
    if let Some(mut kept) = kept {
        // A copy to reuse may have gone since, and a layer that the store does not hold has no
        // other copy than one the origin has.
        let asked = (kept.copies.iter_mut()).filter(|copy| !copy.new || !bound.holds(&copy.name));
        let changed = settle_copies(ctx, bound, &taken, asked).await?;
        if changed || fresh {
            ctx.journal.write_plan(artifact, &kept, fresh)?;
        }
        return Ok((kept, false));
    }
    let mut copies: Vec<SentCopy> = (bound.objects.iter())
        .map(|(object, _)| SentCopy {
            name: object.name,
            copy: CopyId::new_v7(),
            size: object.size,
            new: true,
        })
        .collect();
    settle_copies(ctx, bound, &taken, &mut copies).await?;
    copies.sort_by_key(|a| a.name);
    let plan = SendPlan {
        manifest_digest: order.manifest_digest,
        root_copy: CopyId::new_v7(),
        copies,
    };
    ctx.journal.write_plan(artifact, &plan, true)?;
    Ok((plan, true))
}

/// The plan after a refused commit: what an earlier attempt stored under a copy that stays
/// is found there by a stat.
fn repaired(repair: &CopyRepair, manifest_digest: ContentDigest) -> SendPlan {
    let copies = repair.copies.iter().map(|copy| {
        if repair.stale.contains(&copy.name) {
            SentCopy {
                copy: CopyId::new_v7(),
                new: true,
                ..*copy
            }
        } else {
            *copy
        }
    });
    SendPlan {
        manifest_digest,
        root_copy: CopyId::new_v7(),
        copies: copies.collect(),
    }
}

/// What the cell says of the copies of `names`, asked 4,096 names a call. A lookup that fails, or
/// that answers another number of names than it was asked, says nothing of its names and never
/// fails the publication here: a new copy of an object the store holds is always correct, and
/// only its deduplication is given up.
async fn present<O: PublicationOrigin, R: CopyRegistry>(
    ctx: &SendContext<'_, O, R>,
    names: &[ObjectName],
) -> Result<BTreeMap<ObjectName, Copies>> {
    let mut out = BTreeMap::new();
    for batch in names.chunks(PRESENT_BATCH) {
        ctx.stop.check()?;
        let answers = match ctx.registry.present(ctx.origin.id(), batch).await {
            Ok(answers) if answers.len() == batch.len() => (answers.into_iter())
                .map(|copy| copy.map_or(Copies::Absent, Copies::Present))
                .collect(),
            Ok(answers) => {
                METRICS.present_lookups_failed_total.inc();
                tracing::warn!(
                    answered = answers.len(),
                    asked = batch.len(),
                    "the cell answered another number of names: each object the node holds is stored as a new copy"
                );
                vec![Copies::Unanswered; batch.len()]
            }
            Err(error) => {
                METRICS.present_lookups_failed_total.inc();
                tracing::warn!(
                    %error,
                    names = batch.len(),
                    "the cell could not say which copies are present: each object the node holds is stored as a new copy"
                );
                vec![Copies::Unanswered; batch.len()]
            }
        };
        out.extend(batch.iter().copied().zip(answers));
    }
    Ok(out)
}

/// How the store of one copy ended.
struct Transfer {
    copy: SentCopy,
    key: String,
    outcome: agentrun_origin::Result<UploadOutcome>,
    /// Whether the publication store had other bytes under the object's name.
    damaged: bool,
}

/// Stores each new copy the plan names and the log does not, four at a time; answers the bytes
/// stored and found present. `minted` where the plan was made by this attempt.
async fn upload<O: PublicationOrigin, R: CopyRegistry>(
    ctx: &SendContext<'_, O, R>,
    artifact: &ArtifactId,
    order: &SendOrder,
    plan: &SendPlan,
    minted: bool,
    stored: &BTreeSet<(ObjectName, CopyId)>,
) -> std::result::Result<(u64, u64), SendFailed> {
    let mut open = order.uploads.clone();
    let mut pending = plan
        .copies
        .iter()
        .filter(|c| c.new && !stored.contains(&(c.name, c.copy)))
        .copied();
    let mut in_flight: JoinSet<Transfer> = JoinSet::new();
    let mut first_error: Option<PublicationError> = None;
    let (mut sent_bytes, mut present_bytes) = (0u64, 0u64);
    loop {
        while first_error.is_none() && in_flight.len() < OBJECTS_IN_FLIGHT {
            let Some(copy) = pending.next() else { break };
            if let Err(error) = ctx.stop.check() {
                first_error = Some(error);
                break;
            }
            let physical = PhysicalCopy::new(copy.name, copy.copy);
            let key = physical.key();
            let path = ctx.store.object_path(&copy.name);
            let body = match File::open(&path).context(IoSnafu {
                op: "open",
                path: &path,
            }) {
                Ok(file) => Arc::new(file),
                Err(error) => {
                    first_error = Some(error);
                    break;
                }
            };
            let resume = match open
                .get(&key)
                .map(|kept| kept.parse::<OpenUpload>())
                .transpose()
            {
                Ok(resume) => resume,
                Err(error) => {
                    first_error = Some(OriginSnafu { what: key }.into_error(error));
                    break;
                }
            };
            let origin = Arc::clone(ctx.origin);
            let stop = ctx.stop.clone();
            let store = ctx.store.clone();
            in_flight.spawn(async move {
                let outcome = origin
                    .store_copy(physical, copy.size, resume, body, stop, minted)
                    .await
                    .map(|report| report.outcome);
                let mut damaged = false;
                if matches!(outcome, Err(OriginError::Integrity { .. })) {
                    let look = move || store.has_its_content(&copy.name);
                    let whole = tokio::task::spawn_blocking(look).await;
                    damaged = matches!(whole, Ok(Ok(false)));
                }
                Transfer {
                    copy,
                    key,
                    outcome,
                    damaged,
                }
            });
        }
        let Some(joined) = in_flight.join_next().await else {
            break;
        };
        let Transfer {
            copy,
            key,
            outcome,
            damaged,
        } = match joined.context(TaskSnafu) {
            Ok(done) => done,
            Err(error) => {
                first_error.get_or_insert(error);
                continue;
            }
        };
        match outcome {
            Ok(outcome) => {
                open.remove(&key);
                if let Err(error) = ctx.journal.append_sent(artifact, &copy.name, &copy.copy) {
                    first_error.get_or_insert(error);
                }
                match outcome {
                    UploadOutcome::Stored => {
                        sent_bytes += copy.size;
                        METRICS.sent_bytes_total.add(copy.size);
                    }
                    UploadOutcome::AlreadyPresent => {
                        present_bytes += copy.size;
                        METRICS.present_bytes_total.add(copy.size);
                    }
                }
            }
            Err(error) => {
                if let Some(upload) = error.resumable_upload() {
                    open.insert(key.clone(), upload.to_string());
                }
                let error = if damaged {
                    damaged_object(&copy.name)
                } else {
                    OriginSnafu { what: key }.into_error(error)
                };
                first_error.get_or_insert(error);
            }
        }
    }
    match first_error {
        // The transfers that a stop ended are no failures of the origin.
        Some(_) if ctx.stop.is_stopped() => Err(SendFailed {
            error: StoppedSnafu.build(),
            open,
        }),
        Some(error) => Err(SendFailed { error, open }),
        None => {
            // Uploads of an earlier attempt that no copy of this plan went on with.
            give_up(ctx.origin.as_ref(), &open).await;
            Ok((sent_bytes, present_bytes))
        }
    }
}

/// An object whose bytes in the publication store are not those that its name says. It was moved
/// aside, so the closure is encoded once more.
fn damaged_object(name: &ObjectName) -> PublicationError {
    GoneSnafu {
        what: format!("the bytes of {name}: the publication store had others under its name"),
    }
    .build()
}

/// Ends the open `uploads` at the origin, by key; answers those that it could not.
pub(crate) async fn give_up<O: PublicationOrigin>(
    origin: &O,
    uploads: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut left = BTreeMap::new();
    for (key, upload) in uploads {
        let ended = match upload.parse::<OpenUpload>() {
            Ok(open) => origin.abort_upload(key, &open.id).await,
            Err(error) => Err(error),
        };
        if let Err(error) = ended {
            tracing::warn!(key, upload, %error, "an open upload was not aborted: the origin's own rule for uploads that were never completed ends it");
            left.insert(key.clone(), upload.clone());
        }
    }
    left
}

/// The root: its body, then the bundle, filled group by group in the order a restore reads
/// them, each group whole where the root still fits in 4 MiB with it. A body that does not fit
/// alone refuses the publication.
pub fn build_root(
    store: &PublicationStore,
    encoded: &EncodedPublication,
    plan: &SendPlan,
) -> Result<Vec<u8>> {
    let manifest = encoded.frozen_manifest()?;
    let toolkits = encoded
        .toolkits
        .as_deref()
        .map(RawJson::parse)
        .transpose()
        .context(FormatSnafu {
            what: "the checkpoint's toolkits",
        })?;
    let chain = |chain: &Option<EncodedChain>| -> Option<ChainRef> {
        let chain = chain.as_ref()?;
        Some(ChainRef {
            document: chain
                .identity()
                .unwrap_or_else(|| ChainIdentity::from_bytes([0; 32])),
            objects: chain.objects.iter().map(StoredObject::sized).collect(),
        })
    };
    let mut copies: Vec<CopyEntry> = plan
        .copies
        .iter()
        .map(|c| CopyEntry {
            name: c.name,
            copy: c.copy,
        })
        .collect();
    copies.sort_by_key(|a| a.name);
    let mut root = PublicationRoot {
        artifact_id: encoded.artifact_id,
        manifest,
        template: encoded.template.clone(),
        agent_version: encoded.agent_version,
        closure: encoded.closure(),
        memory_chain: chain(&encoded.memory_chain),
        rootfs_chain: chain(&encoded.rootfs_chain),
        rootfs_base: encoded.rootfs_base.map(|base| RootfsBase {
            layers: base.layers,
            image: SizedObject {
                name: ObjectName::Content(base.image),
                size: base.size,
            },
        }),
        tools: encoded.tools.as_ref().map(|t| SizedObject {
            name: ObjectName::Content(t.digest),
            size: t.size,
        }),
        toolkits,
        image_reads: encoded.image_reads.as_ref().map(StoredObject::sized),
        bundle: Vec::new(),
        copies,
    };
    let mut carried: Vec<Vec<u8>> = Vec::new();
    let mut stored = match encode_root(&root, &carried)? {
        Some(bytes) => bytes,
        None => {
            return TooLargeSnafu {
                reason: "a root body above 4 MiB",
            }
            .fail();
        }
    };
    for mut group in bundle_groups(encoded) {
        // Two files of the same bytes, and two bitmaps of no page, are one object.
        let mut held: BTreeSet<ObjectName> = root.bundle.iter().map(|o| o.name).collect();
        group.retain(|object| held.insert(object.name));
        let extra: u64 = group.iter().map(|o| o.size + 160).sum();
        // One large file keeps its own group out, and none after it.
        if group.is_empty() || stored.len() as u64 + extra > MAX_ROOT_BYTES as u64 {
            continue;
        }
        let mut carried_now = Vec::with_capacity(group.len());
        for object in &group {
            let path = store.object_path(&object.name);
            let bytes = std::fs::read(&path).context(IoSnafu {
                op: "read",
                path: &path,
            })?;
            // A reader checks the root by its digest and trusts what it carries.
            let named = object.name.content();
            if named.is_some_and(|digest| digest != ObjectDigest::of_bytes(&bytes)) {
                store.move_aside(&path)?;
                return Err(damaged_object(&object.name));
            }
            carried_now.push(bytes);
        }
        root.bundle.extend(group.iter().map(StoredObject::sized));
        carried.extend(carried_now);
        match encode_root(&root, &carried)? {
            Some(bytes) => stored = bytes,
            None => {
                root.bundle.truncate(root.bundle.len() - group.len());
                carried.truncate(carried.len() - group.len());
            }
        }
    }
    Ok(stored)
}

/// The stored root, or `None` where it passes 4 MiB.
fn encode_root(root: &PublicationRoot, carried: &[Vec<u8>]) -> Result<Option<Vec<u8>>> {
    let slices: Vec<&[u8]> = carried.iter().map(Vec::as_slice).collect();
    match root.encode(&slices) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.refusal() == Refusal::Size => Ok(None),
        Err(error) => Err(error).context(FormatSnafu {
            what: "the publication root",
        }),
    }
}

/// The bundle's groups, in the order a restore reads them: the disk chain document, the memory
/// chain document, the checkpoint manifest, the closure's other files, and every bitmap and
/// frame index of the memory chain.
fn bundle_groups(encoded: &EncodedPublication) -> Vec<Vec<StoredObject>> {
    let mut groups = Vec::with_capacity(5);
    if let Some(chain) = &encoded.rootfs_chain {
        groups.push(vec![chain.document.clone()]);
    }
    if let Some(chain) = &encoded.memory_chain {
        groups.push(vec![chain.document.clone()]);
    }
    groups.extend(
        encoded
            .blobs
            .iter()
            .find(|b| b.name == encoded.manifest_object)
            .map(|b| vec![b.clone()]),
    );
    let others: Vec<StoredObject> = encoded
        .blobs
        .iter()
        .filter(|b| b.name != encoded.manifest_object)
        .cloned()
        .collect();
    if !others.is_empty() {
        groups.push(others);
    }
    if let Some(chain) = &encoded.memory_chain
        && !chain.bundled.is_empty()
    {
        groups.push(chain.bundled.clone());
    }
    groups
}

#[cfg(test)]
#[path = "send.test.rs"]
mod tests;

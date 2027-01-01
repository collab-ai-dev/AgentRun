//! Publications against an origin that loses replies, answers 503, stops multipart uploads and
//! hangs, and a remote process that dies between and within steps. However a step ends, the
//! next attempt resumes: each object ends with exactly one copy on the origin, the root names
//! every one, and nothing is missing.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../src/testkit.test.rs"]
mod testkit;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use agentrun_artifact_format::{ObjectName, PublicationRoot};
use agentrun_error::BoxError;
use agentrun_origin::{
    CopyKey, DirectoryOrigin, DurableLocation, OpenUpload, Origin, OriginError, PhysicalCopy,
    RootCopy, UploadOutcome, UploadReport,
};
use agentrun_publication::journal::StepJournal;
use agentrun_publication::retry::RetryPolicy;
use agentrun_publication::runner::{Publisher, StepLanes};
use agentrun_publication::store::PublicationStore;
use agentrun_publication::target::{OriginTarget, PublicationOrigin};
use agentrun_publication::{
    Compression, FailureClass, PublicationOutcome, PublicationStep, SendOrder, StepRecord, Stop,
};
use bytes::Bytes;
use parking_lot::Mutex;
use testkit::{Checkpoint, Registry};
use tokio::sync::{Notify, Semaphore};

/// What the origin does wrong, by the number of the store call (from 1).
#[derive(Default)]
struct Script {
    /// Store the copy, then answer as if the reply was lost.
    lose_reply: BTreeSet<usize>,
    /// Answer 503 and store nothing.
    unavailable: BTreeSet<usize>,
    /// Answer a stopped multipart upload with this ID.
    stop_upload: BTreeMap<usize, OpenUpload>,
    /// From this call on, answer nothing but the step's stop, which leaves an upload open.
    hang_from: Option<usize>,
    /// Store the root, then lose the reply.
    lose_root_reply: bool,
}

struct FaultyOrigin {
    inner: OriginTarget,
    script: Mutex<Script>,
    calls: AtomicUsize,
    per_key: Mutex<BTreeMap<String, usize>>,
    resumes: Mutex<Vec<(String, Option<OpenUpload>)>>,
    /// Whether each store of a copy or of a root, in their order, was of one minted for it.
    minted: Mutex<Vec<bool>>,
    /// The uploads aborted: each key and its ID.
    aborts: Mutex<BTreeSet<(String, String)>>,
    hung: Notify,
    entered: Notify,
    gate: Option<Semaphore>,
}

impl FaultyOrigin {
    fn new(dir: &Path, script: Script, gated: bool) -> Self {
        FaultyOrigin {
            inner: OriginTarget::new(Origin::Directory(DirectoryOrigin::new("o1", dir).unwrap())),
            script: Mutex::new(script),
            calls: AtomicUsize::new(0),
            per_key: Mutex::new(BTreeMap::new()),
            resumes: Mutex::new(Vec::new()),
            minted: Mutex::new(Vec::new()),
            aborts: Mutex::new(BTreeSet::new()),
            hung: Notify::new(),
            entered: Notify::new(),
            gate: gated.then(|| Semaphore::new(0)),
        }
    }
}

fn unavailable() -> OriginError {
    OriginError::Status {
        what: "put",
        status: 503,
        code: Some("SlowDown".to_owned()),
        request: None,
        location: snafu::location!(),
    }
}

fn lost() -> OriginError {
    OriginError::Timeout {
        what: "the response head",
        after: Duration::from_secs(60),
        location: snafu::location!(),
    }
}

impl PublicationOrigin for FaultyOrigin {
    fn id(&self) -> &str {
        self.inner.id()
    }

    async fn store_copy(
        &self,
        copy: PhysicalCopy,
        size: u64,
        resume: Option<OpenUpload>,
        body: Arc<File>,
        stop: Stop,
        minted: bool,
    ) -> agentrun_origin::Result<UploadReport> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
        let key = copy.key();
        *self.per_key.lock().entry(key.clone()).or_default() += 1;
        self.resumes.lock().push((key.clone(), resume.clone()));
        self.minted.lock().push(minted);
        self.entered.notify_one();
        if let Some(gate) = &self.gate {
            gate.acquire().await.unwrap().forget();
        }
        let (lose, hang) = {
            let mut script = self.script.lock();
            if script.unavailable.remove(&call) {
                return Err(unavailable());
            }
            if let Some(upload) = script.stop_upload.remove(&call) {
                return Err(OriginError::UploadStopped {
                    upload,
                    source: BoxError::new(unavailable()),
                    location: snafu::location!(),
                });
            }
            (
                script.lose_reply.remove(&call),
                script.hang_from.is_some_and(|from| call >= from),
            )
        };
        if hang {
            self.hung.notify_one();
            stop.stopped().await;
            return Err(OriginError::UploadStopped {
                upload: OpenUpload::new(16 << 20, format!("left-by-{key}")),
                source: BoxError::new(OriginError::GivenUp {
                    location: snafu::location!(),
                }),
                location: snafu::location!(),
            });
        }
        let report = (self.inner)
            .store_copy(copy, size, resume, body, stop, minted)
            .await?;
        if lose {
            return Err(lost());
        }
        Ok(report)
    }

    async fn store_root(
        &self,
        root: RootCopy,
        bytes: Bytes,
        minted: bool,
    ) -> agentrun_origin::Result<UploadOutcome> {
        self.minted.lock().push(minted);
        let outcome = self.inner.store_root(root, bytes, minted).await?;
        if std::mem::take(&mut self.script.lock().lose_root_reply) {
            return Err(lost());
        }
        Ok(outcome)
    }

    async fn abort_upload(&self, key: &str, upload: &str) -> agentrun_origin::Result<()> {
        self.aborts
            .lock()
            .insert((key.to_owned(), upload.to_owned()));
        self.inner.abort_upload(key, upload).await
    }
}

struct Node {
    root: PathBuf,
}

impl Node {
    fn publisher(&self, origin: Arc<FaultyOrigin>) -> Publisher<FaultyOrigin, Registry> {
        Publisher::new(
            PublicationStore::open(&self.root.join("published")).unwrap(),
            StepJournal::open(&self.root.join("state")).unwrap(),
            origin,
            Registry::default(),
            "agentrun-test 1",
            StepLanes::default(),
        )
    }

    fn origin_dir(&self) -> PathBuf {
        self.root.join("origin")
    }

    fn origin(&self, script: Script) -> Arc<FaultyOrigin> {
        Arc::new(FaultyOrigin::new(&self.origin_dir(), script, false))
    }
}

fn encode(checkpoint: &Checkpoint) -> PublicationStep {
    PublicationStep::Encode(Box::new(checkpoint.encode_order(Compression::Lz4)))
}

fn send_of(
    checkpoint: &Checkpoint,
    encoded: &StepRecord,
    uploads: BTreeMap<String, String>,
) -> PublicationStep {
    let PublicationOutcome::Encoded { content } = &encoded.outcome else {
        panic!("not encoded: {encoded:?}");
    };
    PublicationStep::Send(SendOrder {
        artifact_id: checkpoint.artifact,
        manifest_digest: content.manifest_digest,
        uploads,
        peers_only: false,
        granted: Vec::new(),
        repair: None,
    })
}

/// The copies on the origin, by object name; and the roots.
fn on_origin(dir: &Path) -> (BTreeMap<ObjectName, usize>, Vec<String>) {
    let mut objects = BTreeMap::new();
    if let Ok(entries) = fs::read_dir(dir.join("objects")) {
        for entry in entries {
            let file = entry.unwrap().file_name().to_string_lossy().into_owned();
            if let Some(CopyKey::Object(copy)) = CopyKey::parse(&format!("objects/{file}")) {
                *objects.entry(copy.name).or_default() += 1;
            }
        }
    }
    let roots = fs::read_dir(dir.join("roots"))
        .map(|entries| {
            entries
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    (objects, roots)
}

/// The sent outcome's root names every copy, each stored once, nothing more on the origin.
fn assert_complete(dir: &Path, sent: &StepRecord) {
    let PublicationOutcome::Sent {
        location, objects, ..
    } = &sent.outcome
    else {
        panic!("not sent: {sent:?}");
    };
    let (stored, roots) = on_origin(dir);
    assert_eq!(roots.len(), 1, "{roots:?}");
    let location = DurableLocation::parse(location).unwrap();
    let root = fs::read(dir.join(location.root().key())).unwrap();
    let root = PublicationRoot::decode(&root).unwrap().into_root();
    for copy in objects {
        assert_eq!(root.copy_of(&copy.name), Some(copy.copy));
        let key = PhysicalCopy::new(copy.name, copy.copy).key();
        assert_eq!(
            fs::metadata(dir.join(&key)).map(|m| m.len()).ok(),
            Some(copy.size),
            "{key} is missing"
        );
        assert_eq!(
            stored.get(&copy.name),
            Some(&1),
            "{} has one copy",
            copy.name
        );
    }
    assert_eq!(
        stored.len(),
        objects.len(),
        "no copy the root does not name"
    );
}

fn failure(record: &StepRecord) -> (FailureClass, BTreeMap<String, String>) {
    match &record.outcome {
        PublicationOutcome::Failed { class, open, .. } => (*class, open.clone()),
        other => panic!("not failed: {other:?}"),
    }
}

#[tokio::test]
async fn a_lost_reply_is_found_present_and_never_copied_twice() {
    let dir = tempfile::tempdir().unwrap();
    let node = Node {
        root: dir.path().to_path_buf(),
    };
    let checkpoint = Checkpoint::new(&node.root.join("node"));
    let origin = node.origin(Script {
        lose_reply: BTreeSet::from([1, 3]),
        ..Script::default()
    });
    let publisher = node.publisher(Arc::clone(&origin));
    let encoded = publisher.publish(1, encode(&checkpoint)).await.unwrap();
    let first = publisher
        .publish(2, send_of(&checkpoint, &encoded, BTreeMap::new()))
        .await
        .unwrap();
    let (class, _) = failure(&first);
    assert_eq!(class, FailureClass::Retryable);
    // The copies were named by this very attempt: the origin is not asked for any of them.
    assert!(origin.minted.lock().iter().all(|minted| *minted));
    origin.minted.lock().clear();
    // The job waits its jittered 15 s; the retry is a request above the fence.
    let wait = RetryPolicy::default().after(class, 0.5).unwrap();
    assert_eq!(wait, Duration::from_secs(15));
    let sent = publisher
        .publish(3, send_of(&checkpoint, &encoded, BTreeMap::new()))
        .await
        .unwrap();
    assert!(!origin.minted.lock().iter().any(|minted| *minted));
    assert_complete(&node.origin_dir(), &sent);
    let PublicationOutcome::Sent { present_bytes, .. } = &sent.outcome else {
        panic!();
    };
    assert!(
        *present_bytes > 0,
        "the copies whose replies were lost are found present"
    );
}

#[tokio::test]
async fn a_lost_root_reply_keeps_one_root_under_one_location() {
    let dir = tempfile::tempdir().unwrap();
    let node = Node {
        root: dir.path().to_path_buf(),
    };
    let checkpoint = Checkpoint::new(&node.root.join("node"));
    let origin = node.origin(Script {
        lose_root_reply: true,
        ..Script::default()
    });
    let publisher = node.publisher(Arc::clone(&origin));
    let encoded = publisher.publish(1, encode(&checkpoint)).await.unwrap();
    let first = publisher
        .publish(2, send_of(&checkpoint, &encoded, BTreeMap::new()))
        .await
        .unwrap();
    assert_eq!(failure(&first).0, FailureClass::Retryable);
    let (_, roots) = on_origin(&node.origin_dir());
    assert_eq!(roots.len(), 1);
    let calls = origin.calls.load(Ordering::SeqCst);
    let sent = publisher
        .publish(3, send_of(&checkpoint, &encoded, BTreeMap::new()))
        .await
        .unwrap();
    assert_complete(&node.origin_dir(), &sent);
    // Every copy was logged stored: the retry stored only the root, again under its one key.
    assert_eq!(origin.calls.load(Ordering::SeqCst), calls);
    let PublicationOutcome::Sent { location, .. } = &sent.outcome else {
        panic!()
    };
    assert!(location.ends_with(&roots[0]), "{location} {roots:?}");
}

#[tokio::test]
async fn a_503_fails_the_step_as_retryable_and_the_retry_completes() {
    let dir = tempfile::tempdir().unwrap();
    let node = Node {
        root: dir.path().to_path_buf(),
    };
    let checkpoint = Checkpoint::new(&node.root.join("node"));
    let origin = node.origin(Script {
        unavailable: BTreeSet::from([2]),
        ..Script::default()
    });
    let publisher = node.publisher(Arc::clone(&origin));
    let encoded = publisher.publish(1, encode(&checkpoint)).await.unwrap();
    let first = publisher
        .publish(2, send_of(&checkpoint, &encoded, BTreeMap::new()))
        .await
        .unwrap();
    let (class, _) = failure(&first);
    assert_eq!(class, FailureClass::Retryable);
    // The failure is recorded before it answers, and answered again to a repeated request.
    assert_eq!(
        publisher.journal().read(&checkpoint.artifact).unwrap(),
        Some(first.clone())
    );
    let again = publisher
        .publish(2, send_of(&checkpoint, &encoded, BTreeMap::new()))
        .await
        .unwrap();
    assert_eq!(again, first);
    let (stored, roots) = on_origin(&node.origin_dir());
    assert!(roots.is_empty(), "no root before every object");
    assert!(!stored.is_empty());
    // The control process writes the failure down and says so, as it does with every outcome.
    publisher.acknowledge(checkpoint.artifact, 2).unwrap();
    let sent = publisher
        .publish(3, send_of(&checkpoint, &encoded, BTreeMap::new()))
        .await
        .unwrap();
    assert_complete(&node.origin_dir(), &sent);
}

#[tokio::test]
async fn a_stopped_upload_is_resumed_by_the_id_the_outcome_kept() {
    let dir = tempfile::tempdir().unwrap();
    let node = Node {
        root: dir.path().to_path_buf(),
    };
    let checkpoint = Checkpoint::new(&node.root.join("node"));
    let origin = node.origin(Script {
        stop_upload: BTreeMap::from([(1, OpenUpload::new(16 << 20, "upload-7"))]),
        ..Script::default()
    });
    let publisher = node.publisher(Arc::clone(&origin));
    let encoded = publisher.publish(1, encode(&checkpoint)).await.unwrap();
    let first = publisher
        .publish(2, send_of(&checkpoint, &encoded, BTreeMap::new()))
        .await
        .unwrap();
    let (class, open) = failure(&first);
    assert_eq!(class, FailureClass::Retryable);
    assert_eq!(open.len(), 1);
    let (key, upload) = open
        .iter()
        .next()
        .map(|(k, v)| (k.clone(), v.clone()))
        .unwrap();
    assert_eq!(upload, "16777216/upload-7");
    // The job's row keeps the open uploads; the next send names them.
    publisher.acknowledge(checkpoint.artifact, 2).unwrap();
    let sent = publisher
        .publish(3, send_of(&checkpoint, &encoded, open))
        .await
        .unwrap();
    assert_complete(&node.origin_dir(), &sent);
    let resumes = origin.resumes.lock().clone();
    let upload = Some(upload.parse().unwrap());
    assert!(resumes.contains(&(key, upload)), "{resumes:?}");
}

#[tokio::test]
async fn a_cancel_ends_the_transfers_on_their_way_and_aborts_what_they_left_open() {
    let dir = tempfile::tempdir().unwrap();
    let node = Node {
        root: dir.path().to_path_buf(),
    };
    let checkpoint = Checkpoint::new(&node.root.join("node"));
    let origin = node.origin(Script {
        hang_from: Some(2),
        ..Script::default()
    });
    let publisher = node.publisher(Arc::clone(&origin));
    let encoded = publisher.publish(1, encode(&checkpoint)).await.unwrap();
    let step = send_of(&checkpoint, &encoded, BTreeMap::new());
    let sending = {
        let publisher = publisher.clone();
        tokio::spawn(async move { publisher.publish(2, step).await })
    };
    origin.hung.notified().await;
    // The step answers nothing by itself: the transfers end with the cancel.
    let asked = Instant::now();
    publisher.cancel(checkpoint.artifact, 2).await.unwrap();
    assert!(asked.elapsed() < Duration::from_secs(10));
    let ended = sending.await.unwrap().unwrap();
    let PublicationOutcome::Failed { class, open, .. } = &ended.outcome else {
        panic!("{ended:?}");
    };
    assert_eq!(*class, FailureClass::Retryable);
    assert!(!open.is_empty());
    let left: BTreeSet<(String, String)> = (open.iter())
        .map(|(key, upload)| (key.clone(), upload.parse::<OpenUpload>().unwrap().id))
        .collect();
    assert_eq!(*origin.aborts.lock(), left);
}

#[tokio::test]
async fn a_send_goes_on_with_what_the_one_it_took_the_place_of_left_open() {
    let dir = tempfile::tempdir().unwrap();
    let node = Node {
        root: dir.path().to_path_buf(),
    };
    let checkpoint = Checkpoint::new(&node.root.join("node"));
    let origin = node.origin(Script {
        hang_from: Some(1),
        ..Script::default()
    });
    let publisher = node.publisher(Arc::clone(&origin));
    let encoded = publisher.publish(1, encode(&checkpoint)).await.unwrap();
    let step = send_of(&checkpoint, &encoded, BTreeMap::new());
    let first = {
        let (publisher, step) = (publisher.clone(), step.clone());
        tokio::spawn(async move { publisher.publish(2, step).await })
    };
    origin.hung.notified().await;
    // The job's row knows of no upload: it never heard how the first send ended.
    origin.script.lock().hang_from = None;
    let sent = publisher.publish(3, step).await.unwrap();
    assert_complete(&node.origin_dir(), &sent);
    let ended = first.await.unwrap().unwrap();
    let PublicationOutcome::Failed { open, .. } = &ended.outcome else {
        panic!("{ended:?}");
    };
    assert!(!open.is_empty());
    let resumes = origin.resumes.lock().clone();
    for (key, upload) in open {
        let upload = Some(upload.parse().unwrap());
        assert!(resumes.contains(&(key.clone(), upload)), "{resumes:?}");
    }
}

#[test]
fn a_process_that_dies_mid_send_resumes_without_a_second_copy_or_a_missing_one() {
    let dir = tempfile::tempdir().unwrap();
    let node = Node {
        root: dir.path().to_path_buf(),
    };
    let checkpoint = Checkpoint::new(&node.root.join("node"));

    // The first process encodes, stores two objects, and dies while storing the third.
    let first_process = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let encoded = first_process.block_on(async {
        let origin = node.origin(Script {
            hang_from: Some(3),
            ..Script::default()
        });
        let publisher = node.publisher(Arc::clone(&origin));
        let encoded = publisher.publish(1, encode(&checkpoint)).await.unwrap();
        let step = send_of(&checkpoint, &encoded, BTreeMap::new());
        let hung = origin.hung.notified();
        tokio::spawn(async move { publisher.publish(2, step).await });
        tokio::time::timeout(Duration::from_secs(30), hung)
            .await
            .unwrap();
        // Four objects go at once: the two before the hang finish storing, then the process dies.
        let journal = StepJournal::open(&node.root.join("state")).unwrap();
        tokio::time::timeout(Duration::from_secs(30), async {
            while journal.sent(&checkpoint.artifact).unwrap().len() < 2 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        encoded
    });
    first_process.shutdown_background();
    let (stored, roots) = on_origin(&node.origin_dir());
    assert!(!stored.is_empty() && roots.is_empty());
    // The step in flight left no outcome; the plan and the log of stored copies stand.
    let journal = StepJournal::open(&node.root.join("state")).unwrap();
    assert_eq!(
        journal.read(&checkpoint.artifact).unwrap(),
        Some(encoded.clone())
    );
    let plan = journal.read_plan(&checkpoint.artifact).unwrap().unwrap();
    let logged = journal.sent(&checkpoint.artifact).unwrap();
    assert!(!logged.is_empty());

    // The next process: the job issues the step again above the fence.
    let second_process = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let sent = second_process.block_on(async {
        let origin = node.origin(Script::default());
        let publisher = node.publisher(Arc::clone(&origin));
        let sent = publisher
            .publish(3, send_of(&checkpoint, &encoded, BTreeMap::new()))
            .await
            .unwrap();
        // The copies the first process logged were not stored again.
        let calls = origin.per_key.lock().clone();
        for (name, copy) in &logged {
            assert!(!calls.contains_key(&PhysicalCopy::new(*name, *copy).key()));
        }
        sent
    });
    assert_complete(&node.origin_dir(), &sent);
    let PublicationOutcome::Sent { objects, .. } = &sent.outcome else {
        panic!()
    };
    assert_eq!(
        objects, &plan.copies,
        "the resumed send keeps the first plan's copies"
    );
}

#[test]
fn a_process_that_dies_between_steps_sends_from_the_laid_out_record() {
    let dir = tempfile::tempdir().unwrap();
    let node = Node {
        root: dir.path().to_path_buf(),
    };
    let checkpoint = Checkpoint::new(&node.root.join("node"));
    let first_process = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let encoded = first_process.block_on(async {
        let publisher = node.publisher(node.origin(Script::default()));
        publisher.publish(1, encode(&checkpoint)).await.unwrap()
    });
    drop(first_process);
    // The checkpoint is reclaimed meanwhile: the laid-out closure is all the send needs.
    fs::remove_dir_all(&checkpoint.dir).unwrap();
    let second_process = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let sent = second_process.block_on(async {
        let publisher = node.publisher(node.origin(Script::default()));
        // A repeated encode is answered from the record the first process kept.
        let again = publisher.publish(1, encode(&checkpoint)).await.unwrap();
        assert_eq!(again, encoded);
        publisher
            .publish(2, send_of(&checkpoint, &encoded, BTreeMap::new()))
            .await
            .unwrap()
    });
    assert_complete(&node.origin_dir(), &sent);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_request_for_the_running_step_attaches_and_one_above_its_fence_supersedes_it() {
    let dir = tempfile::tempdir().unwrap();
    let node = Node {
        root: dir.path().to_path_buf(),
    };

    // Attach: two requests of one fence run one step.
    let checkpoint = Checkpoint::new(&node.root.join("one"));
    let origin = Arc::new(FaultyOrigin::new(
        &node.origin_dir(),
        Script::default(),
        true,
    ));
    let publisher = node.publisher(Arc::clone(&origin));
    let encoded = publisher.publish(1, encode(&checkpoint)).await.unwrap();
    let entered = origin.entered.notified();
    let first = tokio::spawn({
        let publisher = publisher.clone();
        let step = send_of(&checkpoint, &encoded, BTreeMap::new());
        async move { publisher.publish(2, step).await.unwrap() }
    });
    tokio::time::timeout(Duration::from_secs(30), entered)
        .await
        .unwrap();
    let second = tokio::spawn({
        let publisher = publisher.clone();
        let step = send_of(&checkpoint, &encoded, BTreeMap::new());
        async move { publisher.publish(2, step).await.unwrap() }
    });
    // Below the running step's fence: refused at once.
    let below = publisher
        .publish(1, send_of(&checkpoint, &encoded, BTreeMap::new()))
        .await
        .unwrap_err();
    assert!(matches!(
        below,
        agentrun_publication::PublicationError::Fenced { .. }
    ));
    origin.gate.as_ref().unwrap().add_permits(10_000);
    let (a, b) = (first.await.unwrap(), second.await.unwrap());
    assert_eq!(a, b);
    assert_complete(&node.origin_dir(), &a);
    assert!(origin.per_key.lock().values().all(|calls| *calls == 1));

    // Supersede: a request above the fence stops the running step, then runs.
    let dir = tempfile::tempdir().unwrap();
    let node = Node {
        root: dir.path().to_path_buf(),
    };
    let checkpoint = Checkpoint::new(&node.root.join("two"));
    let origin = Arc::new(FaultyOrigin::new(
        &node.origin_dir(),
        Script::default(),
        true,
    ));
    let publisher = node.publisher(Arc::clone(&origin));
    let encoded = publisher.publish(1, encode(&checkpoint)).await.unwrap();
    let entered = origin.entered.notified();
    let running = tokio::spawn({
        let publisher = publisher.clone();
        let step = send_of(&checkpoint, &encoded, BTreeMap::new());
        async move { publisher.publish(2, step).await.unwrap() }
    });
    tokio::time::timeout(Duration::from_secs(30), entered)
        .await
        .unwrap();
    let above = tokio::spawn({
        let publisher = publisher.clone();
        let step = send_of(&checkpoint, &encoded, BTreeMap::new());
        async move { publisher.publish(3, step).await.unwrap() }
    });
    // The superseding request waits for the stopped step's in-flight copies to settle.
    tokio::time::sleep(Duration::from_millis(50)).await;
    origin.gate.as_ref().unwrap().add_permits(10_000);
    let stopped = running.await.unwrap();
    assert_eq!(stopped.fence, 2);
    assert_eq!(failure(&stopped).0, FailureClass::Retryable);
    let sent = above.await.unwrap();
    assert_eq!(sent.fence, 3);
    assert_complete(&node.origin_dir(), &sent);
    assert_eq!(
        publisher.journal().read(&checkpoint.artifact).unwrap(),
        Some(sent)
    );
}

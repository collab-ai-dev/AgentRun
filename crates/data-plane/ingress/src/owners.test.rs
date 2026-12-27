use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_identity::{NodeTag, SandboxId};
use agentrun_internal_api::models::{
    DataPlaneNode, DataPlaneNodeTable, DataPlaneOwner, InternalErrorCode,
};
use parking_lot::Mutex;

use super::*;

const ID: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";

fn sandbox() -> SandboxId {
    SandboxId::parse(ID).unwrap()
}

/// The tag `ID` encodes.
fn tag() -> String {
    sandbox().tag().to_string()
}

#[derive(Default)]
struct Fake {
    table: Mutex<Vec<(String, String)>>,
    owner: Mutex<Option<Result<String, ApiError>>>,
    asked: AtomicUsize,
    not_here: Mutex<Vec<Vec<NodeTag>>>,
    delay: Mutex<Duration>,
}

impl Fake {
    fn answer(&self, answer: Result<&str, ApiError>) {
        *self.owner.lock() = Some(answer.map(str::to_owned));
    }
}

impl ControlPlane for Fake {
    fn endpoints(&self) -> usize {
        1
    }

    async fn node_table(&self, _passed: &[usize]) -> Result<TableAnswer, ApiError> {
        let table = DataPlaneNodeTable::new(
            self.table
                .lock()
                .iter()
                .map(|(t, a)| DataPlaneNode::new(t.clone(), a.clone()))
                .collect(),
        );
        Ok(TableAnswer { table, endpoint: 0 })
    }

    async fn owner(
        &self,
        sandbox: &SandboxId,
        not_here: &[NodeTag],
        _request_id: Option<RequestId>,
    ) -> Result<DataPlaneOwner, ApiError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.not_here.lock().push(not_here.to_vec());
        let delay = *self.delay.lock();
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        let answer = self.owner.lock().take();
        match answer {
            Some(Ok(address)) => {
                let again = Ok(address.clone());
                *self.owner.lock() = Some(again);
                Ok(DataPlaneOwner::new(sandbox.to_string(), address))
            }
            Some(Err(error)) => {
                let again = match &error {
                    ApiError::Refused {
                        code,
                        status,
                        retry_after,
                        ..
                    } => ApiError::refused(*code, *status, *retry_after),
                    ApiError::Unavailable { reason, .. } => ApiError::unavailable(reason.clone()),
                };
                *self.owner.lock() = Some(Err(again));
                Err(error)
            }
            None => Err(ApiError::unavailable("no answer scripted")),
        }
    }
}

fn settings() -> LookupSettings {
    LookupSettings {
        route_cache_entries: 1024,
        refresh_period: Duration::from_secs(10),
        unknown_tag_refresh: Duration::from_millis(1),
    }
}

async fn lookup(fake: &Arc<Fake>) -> OwnerLookup<Fake> {
    let lookup = OwnerLookup::new(Arc::clone(fake), settings(), None);
    lookup.refresh().await.unwrap();
    lookup
}

/// A refusal whose wait is not what the test is about.
fn refuse(refusal: Refusal) -> Option<Refusal> {
    Some(refusal)
}

fn refused(candidate: Candidate) -> Option<Refusal> {
    match candidate {
        Candidate::Refuse { refusal, .. } => Some(refusal),
        Candidate::Owner { .. } => None,
    }
}

fn owner(origin: &str, source: LookupSource) -> Candidate {
    Candidate::Owner {
        origin: Arc::from(origin),
        source,
    }
}

#[tokio::test]
async fn the_tag_node_comes_first_then_the_api_then_the_cache() {
    let fake = Arc::new(Fake::default());
    fake.table
        .lock()
        .push((tag(), "http://10.0.0.1:8443".to_owned()));
    fake.answer(Ok("http://10.0.0.2:8443/"));
    let lookup = lookup(&fake).await;
    assert!(lookup.ready());
    let mut attempts = Attempts::default();
    assert_eq!(
        lookup.next(&sandbox(), &attempts).await,
        owner("http://10.0.0.1:8443", LookupSource::Tag)
    );
    attempts.not_here(&Arc::from("http://10.0.0.1:8443"));
    assert_eq!(
        lookup.next(&sandbox(), &attempts).await,
        owner("http://10.0.0.2:8443", LookupSource::Api)
    );
    assert_eq!(fake.asked.load(Ordering::SeqCst), 1);
    assert_eq!(
        fake.not_here.lock()[0],
        vec![sandbox().tag()],
        "the API is told which nodes said not_here"
    );
    // The next request goes to the cached owner first, with no question.
    assert_eq!(
        lookup.next(&sandbox(), &Attempts::default()).await,
        owner("http://10.0.0.2:8443", LookupSource::Cache)
    );
    assert_eq!(fake.asked.load(Ordering::SeqCst), 1);
    // Passing the cached owner drops its entry.
    lookup.passed(&sandbox(), "http://10.0.0.2:8443");
    assert!(lookup.cached_routes() == 0);
}

#[tokio::test]
async fn an_api_answer_naming_a_passed_node_is_unavailable() {
    let fake = Arc::new(Fake::default());
    fake.table
        .lock()
        .push((tag(), "http://10.0.0.1:8443".to_owned()));
    fake.answer(Ok("http://10.0.0.1:8443"));
    let lookup = lookup(&fake).await;
    let mut attempts = Attempts::default();
    attempts.not_here(&Arc::from("http://10.0.0.1:8443"));
    assert_eq!(
        refused(lookup.next(&sandbox(), &attempts).await),
        refuse(Refusal::OwnerUnavailable)
    );
    assert!(
        lookup.cached_routes() == 0,
        "a route this request found wrong is not kept"
    );
    assert!(lookup.refusals.is_empty(), "the sandbox exists");
}

#[tokio::test]
async fn refusals_are_remembered_for_their_time() {
    let fake = Arc::new(Fake::default());
    fake.answer(Err(ApiError::refused(InternalErrorCode::Gone, 410, None)));
    let lookup = lookup(&fake).await;
    assert_eq!(
        refused(lookup.next(&sandbox(), &Attempts::default()).await),
        refuse(Refusal::Gone)
    );
    // The tombstone is remembered ahead of the tag node.
    fake.table
        .lock()
        .push((tag(), "http://10.0.0.1:8443".to_owned()));
    lookup.refresh().await.unwrap();
    assert_eq!(
        refused(lookup.next(&sandbox(), &Attempts::default()).await),
        refuse(Refusal::Gone)
    );
    assert_eq!(fake.asked.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
async fn an_absence_is_remembered_after_the_tag_node_and_an_archive_for_a_moment() {
    for (code, status, refusal, memory) in [
        (
            InternalErrorCode::NotFound,
            404,
            Refusal::NotFound,
            ABSENT_MEMORY,
        ),
        (
            InternalErrorCode::ExplicitResumeRequired,
            409,
            Refusal::OwnerUnresolved,
            ARCHIVED_MEMORY,
        ),
    ] {
        let fake = Arc::new(Fake::default());
        fake.table
            .lock()
            .push((tag(), "http://10.0.0.1:8443".to_owned()));
        fake.answer(Err(ApiError::refused(code, status, None)));
        let lookup = lookup(&fake).await;
        let mut passed = Attempts::default();
        passed.not_here(&Arc::from("http://10.0.0.1:8443"));
        let next = async || refused(lookup.next(&sandbox(), &passed).await);
        assert_eq!(next().await, refuse(refusal));
        // A new request still tries the tag node first; once it passes, the memory answers.
        assert_eq!(
            lookup.next(&sandbox(), &Attempts::default()).await,
            owner("http://10.0.0.1:8443", LookupSource::Tag)
        );
        tokio::time::advance(memory - Duration::from_millis(1)).await;
        assert_eq!(next().await, refuse(refusal));
        assert_eq!(fake.asked.load(Ordering::SeqCst), 1);
        tokio::time::advance(Duration::from_millis(2)).await;
        next().await;
        assert_eq!(fake.asked.load(Ordering::SeqCst), 2, "forgotten: {code}");
    }
}

#[tokio::test]
async fn every_api_refusal_has_its_answer() {
    for (code, status, expected) in [
        (InternalErrorCode::NotFound, 404, Refusal::NotFound),
        (InternalErrorCode::AttemptCancelled, 404, Refusal::NotFound),
        (
            InternalErrorCode::ExplicitResumeRequired,
            409,
            Refusal::OwnerUnresolved,
        ),
        (InternalErrorCode::Gone, 410, Refusal::Gone),
        (InternalErrorCode::Restoring, 503, Refusal::Restoring),
        (
            InternalErrorCode::OwnerUnavailable,
            503,
            Refusal::OwnerUnavailable,
        ),
        (InternalErrorCode::Internal, 500, Refusal::OwnerUnavailable),
    ] {
        let fake = Arc::new(Fake::default());
        fake.answer(Err(ApiError::refused(code, status, None)));
        let lookup = lookup(&fake).await;
        assert_eq!(
            refused(lookup.next(&sandbox(), &Attempts::default()).await),
            refuse(expected),
            "{code}"
        );
    }
    let fake = Arc::new(Fake::default());
    fake.answer(Err(ApiError::unavailable("down")));
    let lookup = lookup(&fake).await;
    assert_eq!(
        refused(lookup.next(&sandbox(), &Attempts::default()).await),
        refuse(Refusal::OwnerUnavailable)
    );
}

#[tokio::test]
async fn no_refusal_is_remembered_while_a_node_was_unreachable() {
    let fake = Arc::new(Fake::default());
    fake.table
        .lock()
        .push((tag(), "http://10.0.0.1:8443".to_owned()));
    fake.answer(Err(ApiError::refused(
        InternalErrorCode::NotFound,
        404,
        None,
    )));
    let lookup = lookup(&fake).await;
    let mut attempts = Attempts::default();
    attempts.unreachable(&Arc::from("http://10.0.0.1:8443"));
    assert_eq!(
        refused(lookup.next(&sandbox(), &attempts).await),
        refuse(Refusal::NotFound)
    );
    lookup.next(&sandbox(), &attempts).await;
    assert_eq!(
        fake.asked.load(Ordering::SeqCst),
        2,
        "nothing was remembered"
    );
}

#[tokio::test]
async fn one_question_per_sandbox_and_candidate_set_at_a_time() {
    let fake = Arc::new(Fake::default());
    fake.answer(Ok("http://10.0.0.2:8443"));
    *fake.delay.lock() = Duration::from_millis(100);
    let lookup = Arc::new(lookup(&fake).await);
    let mut tasks = Vec::new();
    for _ in 0..32 {
        let lookup = Arc::clone(&lookup);
        tasks.push(tokio::spawn(async move {
            lookup.resolve(&sandbox(), &Attempts::default()).await
        }));
    }
    for task in tasks {
        assert_eq!(
            task.await.unwrap(),
            owner("http://10.0.0.2:8443", LookupSource::Api)
        );
    }
    assert_eq!(fake.asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn an_answer_for_another_sandbox_or_with_a_bad_origin_is_unavailable() {
    let fake = Arc::new(Fake::default());
    fake.answer(Ok("not a url"));
    let lookup = lookup(&fake).await;
    assert_eq!(
        refused(lookup.next(&sandbox(), &Attempts::default()).await),
        refuse(Refusal::OwnerUnavailable)
    );
}

#[tokio::test]
async fn without_a_node_table_every_request_asks_an_api_server() {
    let fake = Arc::new(Fake::default());
    fake.answer(Ok("http://10.0.0.2:8443"));
    let lookup = OwnerLookup::new(Arc::clone(&fake), settings(), None);
    assert!(!lookup.ready());
    assert_eq!(
        lookup.next(&sandbox(), &Attempts::default()).await,
        owner("http://10.0.0.2:8443", LookupSource::Api)
    );
}

fn at(origin: &str) -> Arc<str> {
    Arc::from(origin)
}

/// A lookup whose tag node opened no connection to a request for the test's sandbox.
async fn behind_a_dead_node(fake: &Arc<Fake>) -> (OwnerLookup<Fake>, Attempts) {
    fake.table
        .lock()
        .push((tag(), "http://10.0.0.1:8443".to_owned()));
    let lookup = lookup(fake).await;
    let dead = at("http://10.0.0.1:8443");
    let mut attempts = Attempts::default();
    lookup.peers().unreachable(&dead);
    attempts.unreachable(&dead);
    (lookup, attempts)
}

#[tokio::test(start_paused = true)]
async fn no_owner_is_remembered_only_while_its_node_is_unreachable() {
    let fake = Arc::new(Fake::default());
    let (lookup, attempts) = behind_a_dead_node(&fake).await;
    fake.answer(Err(ApiError::refused(
        InternalErrorCode::OwnerUnavailable,
        503,
        Some(Duration::from_secs(30)),
    )));
    let no_owner = refuse(Refusal::OwnerUnavailable);
    assert_eq!(refused(lookup.next(&sandbox(), &attempts).await), no_owner);
    // The next requests cost neither a dial nor a question.
    for _ in 0..10 {
        assert_eq!(
            refused(lookup.next(&sandbox(), &Attempts::default()).await),
            no_owner
        );
    }
    assert_eq!(fake.asked.load(Ordering::SeqCst), 1);
    // The node answers another sandbox: this one is tried there at once.
    lookup.peers().answered("http://10.0.0.1:8443");
    assert_eq!(
        lookup.next(&sandbox(), &Attempts::default()).await,
        owner("http://10.0.0.1:8443", LookupSource::Tag)
    );
    assert!(lookup.refusals.is_empty());

    // And without any answer, one second later.
    lookup.peers().unreachable(&at("http://10.0.0.1:8443"));
    assert_eq!(refused(lookup.next(&sandbox(), &attempts).await), no_owner);
    tokio::time::advance(Duration::from_millis(1_001)).await;
    assert_eq!(
        lookup.next(&sandbox(), &Attempts::default()).await,
        owner("http://10.0.0.1:8443", LookupSource::Tag)
    );
}

#[tokio::test(start_paused = true)]
async fn an_unreachable_node_is_used_when_no_api_server_knows_better() {
    let fake = Arc::new(Fake::default());
    let (lookup, _) = behind_a_dead_node(&fake).await;
    let known = owner("http://10.0.0.1:8443", LookupSource::Tag);
    fake.answer(Err(ApiError::unavailable("down")));
    assert_eq!(
        lookup.next(&sandbox(), &Attempts::default()).await,
        known,
        "the mark never refuses a request"
    );
    fake.answer(Ok("http://10.0.0.1:8443"));
    assert_eq!(lookup.next(&sandbox(), &Attempts::default()).await, known);
    assert_eq!(
        fake.asked.load(Ordering::SeqCst),
        1,
        "the question stands for the time of the mark"
    );
    // A node that moved is asked about when its route is marked too.
    fake.answer(Ok("http://10.0.0.2:8443"));
    let mut attempts = Attempts::default();
    attempts.not_here(&at("http://10.0.0.1:8443"));
    lookup.next(&sandbox(), &attempts).await;
    lookup.peers().silent(&at("http://10.0.0.2:8443"));
    fake.answer(Ok("http://10.0.0.3:8443"));
    tokio::time::advance(SILENT_MEMORY - Duration::from_millis(1)).await;
    assert_eq!(
        lookup.next(&sandbox(), &Attempts::default()).await,
        owner("http://10.0.0.2:8443", LookupSource::Cache),
        "asked less than five seconds ago"
    );
    lookup.peers().silent(&at("http://10.0.0.2:8443"));
    tokio::time::advance(Duration::from_millis(2)).await;
    assert_eq!(
        lookup.next(&sandbox(), &Attempts::default()).await,
        owner("http://10.0.0.3:8443", LookupSource::Api)
    );
}

#[tokio::test(start_paused = true)]
async fn a_restore_is_named_and_its_wait_counts_down() {
    let fake = Arc::new(Fake::default());
    let restoring = |wait| Err(ApiError::refused(InternalErrorCode::Restoring, 503, wait));
    fake.answer(restoring(Some(Duration::from_secs(5))));
    let lookup = lookup(&fake).await;
    let waits = |secs| Candidate::Refuse {
        refusal: Refusal::Restoring,
        retry_after: Duration::from_secs(secs),
    };
    let next = || async { lookup.next(&sandbox(), &Attempts::default()).await };
    assert_eq!(next().await, waits(5));
    tokio::time::advance(Duration::from_secs(2)).await;
    assert_eq!(next().await, waits(3));
    assert_eq!(fake.asked.load(Ordering::SeqCst), 1);

    // A wait that would hide the sandbox for a day is cut.
    tokio::time::advance(Duration::from_secs(3)).await;
    fake.answer(restoring(Some(Duration::from_secs(86_400))));
    assert_eq!(next().await, waits(60));
    tokio::time::advance(LONGEST_MEMORY).await;
    fake.answer(restoring(None));
    assert_eq!(next().await, waits(1));
    assert_eq!(fake.asked.load(Ordering::SeqCst), 3);
}

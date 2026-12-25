use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_error::OperationKind;
use agentrun_internal_api::models as internal;
use ahash::AHashSet;
use axum::Json;
use axum::routing::post;
use http_body_util::BodyExt;

use super::*;
use crate::auth::Tables;
use crate::clock::SystemClock;
use crate::keyring::{Credential, Keyring};
use crate::policy::PolicyHolder;
use crate::rate::TenantRate;
use crate::testkit::{TENANT, policy, snapshot};
use crate::transport::RouterTransport;

const STORE: &str = "http://store";
const TOKEN: &str = "a-tenant-token-of-the-stream-tests";

/// A store of operations that counts the reads it serves.
#[derive(Debug, Default)]
struct Operations {
    rows: Mutex<AHashMap<Uuid, internal::InternalOperationView>>,
    reads: AtomicUsize,
}

impl Operations {
    fn router(self: &Arc<Self>) -> axum::Router {
        let rows = Arc::clone(self);
        axum::Router::new().route(
            "/internal/v1/operations:query",
            post(move |Json(query): Json<OperationQuery>| async move {
                rows.reads.fetch_add(1, Ordering::Relaxed);
                let held = rows.rows.lock();
                let operations = query
                    .operations
                    .iter()
                    .filter_map(|known| {
                        held.get(&known.operation_id)
                            .filter(|view| view.revision > known.revision)
                    })
                    .cloned()
                    .collect();
                Json(internal::OperationChanges { operations })
            }),
        )
    }

    fn put(&self, id: Uuid, revision: u64, status: internal::OperationStatus) {
        self.rows.lock().insert(id, view(id, revision, status));
    }
}

fn view(
    id: Uuid,
    revision: u64,
    status: internal::OperationStatus,
) -> internal::InternalOperationView {
    internal::InternalOperationView {
        operation_id: id,
        tenant_id: TENANT.into(),
        idempotency_key: "k".into(),
        request_digest: format!("sha256:{}", "0".repeat(64)),
        sandbox_id: None,
        kind: internal::OperationKind::TemplatePublish,
        status,
        phase: internal::OperationPhase::Finalizing,
        revision,
        requested_completion: internal::RequestedCompletion::ArchiveCommitted,
        coordinator_plan: None,
        artifact_stage: None,
        artifact_progress: None,
        sandbox_progress: None,
        children: Vec::new(),
        result: None,
        error: None,
        deadline: None,
        created_at: 10,
        updated_at: 20,
        template_write: None,
    }
}

fn id(n: u128) -> Uuid {
    Uuid::from_bytes(n.to_be_bytes())
}

fn tenant() -> TenantId {
    TenantId::parse(TENANT).unwrap()
}

struct Rig {
    store: Arc<Operations>,
    templates: Arc<TemplateCatalog>,
    watch: Arc<OperationWatch>,
    auth: Arc<Auth>,
    stopping: CancellationToken,
}

const RUNS: internal::OperationStatus = internal::OperationStatus::Running;
const DONE: internal::OperationStatus = internal::OperationStatus::Completed;

impl Rig {
    fn new(bounds: StreamBounds) -> Rig {
        let store = Arc::new(Operations::default());
        let transport = RouterTransport::new();
        transport.serve(STORE, store.router());
        let client = StoreClient::new(Arc::new(transport), STORE, Arc::from("token"));
        let templates = Arc::new(TemplateCatalog::new(client.template_generation()));
        let watch = Arc::new(OperationWatch::new(
            Arc::new(client),
            Arc::clone(&templates),
            bounds,
        ));
        let policies = Arc::new(PolicyHolder::new());
        policies.install(snapshot(1, vec![policy(TENANT, 1, false)]));
        let mut keyring = Keyring::new();
        let credential = Credential::Tenant {
            tenant: tenant(),
            epoch: 1,
        };
        keyring.insert(TOKEN.as_bytes(), credential).unwrap();
        let tables = Tables {
            keyring,
            revoked: AHashSet::new(),
        };
        let auth = Auth::new(
            tables,
            policies,
            Arc::new(TenantRate::new(Arc::new(SystemClock::new()))),
        );
        tokio::spawn(Arc::clone(&watch).run());
        Rig {
            store,
            templates,
            watch,
            auth: Arc::new(auth),
            stopping: CancellationToken::new(),
        }
    }

    fn open(&self, id: Uuid, last: u64) -> Response {
        let now = self.store.rows.lock()[&id].clone();
        let bearer = HeaderValue::from_str(&format!("Bearer {TOKEN}")).unwrap();
        let opener = Opener {
            credential: HeaderMap::from_iter([(header::AUTHORIZATION, bearer)]),
            auth: Arc::clone(&self.auth),
            stopping: self.stopping.clone(),
        };
        let place = self.watch.place(tenant()).unwrap();
        stream(place, opener, id, convert::operation(&now).unwrap(), last)
    }
}

const WIDE: StreamBounds = StreamBounds {
    tenant: 1_000,
    replica: 1_000,
};

/// The next text of a stream, and how long it took.
async fn next(body: &mut Body) -> (Option<String>, Duration) {
    let asked = Instant::now();
    let text = body.frame().await.map(|frame| {
        let data = frame.unwrap().into_data().unwrap();
        String::from_utf8(data.to_vec()).unwrap()
    });
    (text, asked.elapsed())
}

#[tokio::test(start_paused = true)]
async fn a_stream_sends_the_newest_snapshot_and_ends_with_the_operation() {
    let rig = Rig::new(WIDE);
    rig.store.put(id(1), 3, RUNS);
    let mut body = rig.open(id(1), 0).into_body();
    let (first, _) = next(&mut body).await;
    assert!(
        first
            .unwrap()
            .starts_with("event: operation\nid: 3\ndata: {")
    );
    // Two revisions between two reads: the newest is enough.
    rig.store.put(id(1), 5, RUNS);
    let (skipped, waited) = next(&mut body).await;
    assert!(skipped.unwrap().starts_with("event: operation\nid: 5\n"));
    assert!(waited <= POLL + POLL / 2, "{waited:?}");
    rig.store.put(id(1), 6, DONE);
    let (last, _) = next(&mut body).await;
    assert!(last.unwrap().contains("\"state\":\"succeeded\""));
    assert_eq!(next(&mut body).await, (None, Duration::ZERO));
    drop(body);

    // A client that holds the end is told that nothing follows; one that does not gets it.
    assert_eq!(rig.open(id(1), 6).status(), StatusCode::NO_CONTENT);
    let late = rig.open(id(1), 5);
    assert_eq!(late.status(), StatusCode::OK);
    let mut late = late.into_body();
    assert!(next(&mut late).await.0.unwrap().contains("id: 6\n"));
    assert_eq!(next(&mut late).await.0, None);
}

/// The end of a build that a stream tells is news of the name too: nothing that was read of it
/// before is answered after.
#[tokio::test(start_paused = true)]
async fn a_stream_that_tells_the_end_of_a_build_ends_what_was_read_of_its_name() {
    let rig = Rig::new(WIDE);
    rig.store.put(id(1), 3, RUNS);
    let mut body = rig.open(id(1), 0).into_body();
    next(&mut body).await;
    assert_eq!(rig.templates.known().revision, 0);
    let mut done = view(id(1), 4, DONE);
    done.template_write = Some(internal::StoreTemplateWrite {
        owner: TENANT.to_owned(),
        name: "python".to_owned(),
        mark: 7,
    });
    rig.store.rows.lock().insert(id(1), done);
    let (last, _) = next(&mut body).await;
    assert!(last.unwrap().contains("\"state\":\"succeeded\""));
    assert_eq!(rig.templates.known().revision, 7);
}

#[tokio::test(start_paused = true)]
async fn a_thousand_streams_of_six_hundred_operations_are_two_reads_a_second() {
    let rig = Rig::new(WIDE);
    let mut bodies = Vec::new();
    for n in 0..1_000 {
        let id = id(1 + n % 600);
        rig.store.put(id, 1, RUNS);
        bodies.push(rig.open(id, 1).into_body());
    }
    tokio::time::sleep(POLL * 5 + POLL / 2).await;
    assert_eq!(rig.store.reads.load(Ordering::Relaxed), 10);
    // Without a stream nothing is read.
    drop(bodies);
    tokio::time::sleep(POLL * 2).await;
    let read = rig.store.reads.load(Ordering::Relaxed);
    tokio::time::sleep(POLL * 60).await;
    assert_eq!(rig.store.reads.load(Ordering::Relaxed), read);
}

#[tokio::test(start_paused = true)]
async fn a_stream_past_a_bound_is_refused_and_one_that_closes_gives_its_place_back() {
    let rig = Rig::new(StreamBounds {
        tenant: 2,
        replica: 3,
    });
    rig.store.put(id(1), 1, RUNS);
    let first = rig.open(id(1), 0);
    let _second = rig.open(id(1), 0);
    let refused = rig.watch.place(tenant()).unwrap_err();
    let refused = crate::answer::error_response(&refused, OperationKind::Other);
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(refused.headers()[header::RETRY_AFTER], "5");
    let other = TenantId::parse("tenant02").unwrap();
    let _third = rig.watch.place(other).unwrap();
    assert!(rig.watch.place(other).is_err(), "the replica's own bound");
    // The client leaves: nothing has to be sent to it first.
    drop(first);
    drop(rig.watch.place(tenant()).unwrap());
}

#[tokio::test(start_paused = true)]
async fn a_silent_stream_ends_soon_after_its_credential() {
    let rig = Rig::new(WIDE);
    rig.store.put(id(1), 1, RUNS);
    let mut body = rig.open(id(1), 1).into_body();
    assert_eq!(
        next(&mut body).await,
        (Some(": keep-alive\n\n".to_owned()), KEEP_ALIVE)
    );
    rig.auth
        .policies()
        .install(snapshot(2, vec![policy(TENANT, 2, false)]));
    assert_eq!(next(&mut body).await, (None, KEEP_ALIVE));

    // Nor does it read what comes after.
    rig.auth
        .policies()
        .install(snapshot(3, vec![policy(TENANT, 1, false)]));
    let mut body = rig.open(id(1), 1).into_body();
    rig.auth
        .policies()
        .install(snapshot(4, vec![policy(TENANT, 1, true)]));
    rig.store.put(id(1), 2, RUNS);
    assert_eq!(next(&mut body).await.0, None);
}

#[tokio::test(start_paused = true)]
async fn a_stream_ends_when_the_replica_stops_and_after_half_an_hour() {
    let rig = Rig::new(WIDE);
    rig.store.put(id(1), 1, RUNS);
    let opened = Instant::now();
    let mut body = rig.open(id(1), 1).into_body();
    let mut last = None;
    while let (Some(text), _) = next(&mut body).await {
        last = Some(text);
    }
    assert_eq!(opened.elapsed(), LIFE);
    assert_eq!(last.unwrap(), ": open the stream again\n\n");

    let mut body = rig.open(id(1), 1).into_body();
    let stopping = rig.stopping.clone();
    let stop = async {
        tokio::time::sleep(POLL).await;
        stopping.cancel();
    };
    let (text, ()) = tokio::join!(next(&mut body), stop);
    assert_eq!(text, (Some(": open the stream again\n\n".to_owned()), POLL));
    assert_eq!(next(&mut body).await.0, None);
}

//! What the worker's clients of the API servers and of the nodes send: a server on a loopback
//! socket records each request, and each method has its line in a table. The decisions of the
//! worker are tested against fakes, which would not see a wrong path or another role's token.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_cp_admin::api::{HttpApiServers, MigratorApi, WarmApi};
use agentrun_cp_admin::http::HttpClient;
use agentrun_cp_admin::nodes::{EncodedPush, HttpNodes, NodeApi, NodeTarget};
use agentrun_cp_admin::{CallError, CallResult};
use agentrun_error::ErrorExt;
use agentrun_identity::Uuid;
use agentrun_internal_api::models::{
    InternalErrorCode, MigrationRequest, NodeArtifactReleaseRequest, NodeCancelCreateRequest,
    NodeContactQuery, NodeForkSourceRequest, NodeInstanceKey, NodeMaterializeRequest,
    NodePublicationRequest, NodeRestoreAttempt, NodeRestoreFence, NodeTemplatePrepareRequest,
    NodeTemplatePublishRequest, NodeToolkitBuildRequest, TemplateTargetPush, WarmCreateRequest,
    WarmResolveRequest, WarmStockKillRequest, WarmStockListRequest,
};
use agentrun_secret_file::{NodeTokens, Token};
use axum::body::Bytes;
use axum::extract::State;
use axum::response::{AppendHeaders, IntoResponse};
use http::header::RETRY_AFTER;
use http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
use parking_lot::Mutex;
use serde_json::Value;
use tokio::net::TcpListener;

const LONG: Duration = Duration::from_secs(60);
const REFUSAL: &str = r#"{"code":"lifecycle_conflict","message":"no","retryable":false,"request_id":"0190e1f0000070008000000000000000"}"#;
const NO_ROOM: &str = r#"{"code":"capacity_unavailable","message":"no room","retryable":true,"request_id":"0190e1f0000070008000000000000000"}"#;

/// A request as it arrived.
#[derive(Debug, PartialEq)]
struct Request {
    line: String,
    authorization: String,
    idempotency_key: Option<String>,
    content_type: Option<String>,
    body: Option<Value>,
}

/// A server that records what it is asked and answers everything alike.
#[derive(Clone)]
struct Recorder {
    requests: Arc<Mutex<Vec<Request>>>,
    status: StatusCode,
    body: &'static str,
    retry_after: Option<HeaderValue>,
    after: Duration,
}

impl Recorder {
    fn new(status: StatusCode, body: &'static str) -> Self {
        Recorder {
            requests: Arc::default(),
            status,
            body,
            retry_after: None,
            after: Duration::ZERO,
        }
    }

    /// Serves until the test ends; answers the base URL.
    async fn serve(&self) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let app = axum::Router::new()
            .fallback(record)
            .with_state(self.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        base
    }

    fn take(&self) -> Vec<Request> {
        std::mem::take(&mut self.requests.lock())
    }
}

async fn record(
    State(recorder): State<Recorder>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let header = |name: &str| {
        let value = headers.get(name)?;
        Some(value.to_str().unwrap().to_owned())
    };
    recorder.requests.lock().push(Request {
        line: format!("{method} {uri}"),
        authorization: header("authorization").unwrap_or_default(),
        idempotency_key: header("idempotency-key"),
        content_type: header("content-type"),
        body: (!body.is_empty()).then(|| serde_json::from_slice(&body).unwrap()),
    });
    tokio::time::sleep(recorder.after).await;
    let retry_after = recorder.retry_after.map(|secs| (RETRY_AFTER, secs));
    (recorder.status, AppendHeaders(retry_after), recorder.body)
}

/// A base URL at which nobody listens.
async fn gone() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    format!("http://{}", listener.local_addr().unwrap())
}

/// One method of a client: the request that it has to send, and whether it waits until virtual
/// machines started or ended, which has a deadline of its own.
struct Case<'a> {
    line: String,
    body: Option<Value>,
    waits: bool,
    call: Pin<Box<dyn Future<Output = CallResult<()>> + Send + 'a>>,
}

/// The case of `call`, which sends `body` to `line`.
fn case<'a, B: serde::Serialize, T>(
    line: &str,
    body: Option<&B>,
    call: impl Future<Output = CallResult<T>> + Send + 'a,
) -> Case<'a> {
    Case {
        line: line.to_owned(),
        body: body.map(|body| serde_json::to_value(body).unwrap()),
        waits: false,
        call: Box::pin(async move { call.await.map(drop) }),
    }
}

impl Case<'_> {
    fn waits(mut self) -> Self {
        self.waits = true;
        self
    }
}

const NONE: Option<&()> = None;
const KEY: &str = "evacuation:node-a:7";

/// A request that lives as long as the test.
fn kept<T: Default>() -> &'static T {
    Box::leak(Box::default())
}

fn id(n: u128) -> Uuid {
    Uuid::from_bytes(n.to_be_bytes())
}

/// Every method of the API servers' client. A question to all servers has at most `within`.
fn api_cases(api: &HttpApiServers, within: Duration) -> Vec<Case<'_>> {
    let resolve: &WarmResolveRequest = kept();
    let create: &WarmCreateRequest = kept();
    let list: &WarmStockListRequest = kept();
    let kill: &WarmStockKillRequest = kept();
    let migrate: &MigrationRequest = kept();
    let heard: &NodeContactQuery = Box::leak(Box::new(NodeContactQuery {
        instances: vec![NodeInstanceKey::new("node-a".to_owned(), id(7))],
    }));
    let migration = format!("/internal/v1/migrations/{}", id(9));
    let stock = "POST /internal/v1/warm-stock";
    vec![
        case(
            &format!("{stock}:resolve"),
            Some(resolve),
            api.resolve(resolve, 0),
        ),
        case(&format!("{stock}:create"), Some(create), api.create(create)).waits(),
        case(&format!("{stock}:list"), Some(list), api.list(list)),
        case(&format!("{stock}:kill"), Some(kill), api.kill(kill)).waits(),
        case(
            &format!("POST {migration}:advance"),
            NONE,
            api.advance(id(9)),
        ),
        case(
            "POST /internal/v1/migrations",
            Some(migrate),
            api.migrate(migrate, KEY),
        ),
        case(&format!("GET {migration}"), NONE, api.migration(id(9))),
        case(
            "POST /internal/v1/sandboxes/sbx-1:recover",
            NONE,
            api.recover("sbx-1"),
        ),
        case("POST /internal/v1/nodes:heard", Some(heard), async move {
            api.heard(heard, within).await.remove(0)
        }),
    ]
}

/// Every method of the nodes' client.
fn node_cases<'a>(nodes: &'a HttpNodes, node: &'a NodeTarget) -> Vec<Case<'a>> {
    let push: &TemplateTargetPush = kept();
    let encoded: &EncodedPush = Box::leak(Box::new(EncodedPush::of(push).unwrap()));
    let attempt: &NodeRestoreAttempt = kept();
    let fence: &NodeRestoreFence = kept();
    let release: &NodeArtifactReleaseRequest = kept();
    let cancel: &NodeCancelCreateRequest = kept();
    let source: &NodeForkSourceRequest = kept();
    let prepare: &NodeTemplatePrepareRequest = kept();
    let publish: &NodeTemplatePublishRequest = kept();
    let child: &NodeMaterializeRequest = kept();
    let publication: &NodePublicationRequest = kept();
    let build: &NodeToolkitBuildRequest = kept();
    let sandbox = "POST /internal/v1/sandboxes/sbx-1";
    let artifact = "/internal/v1/artifacts/art-1";
    vec![
        case(
            "PUT /internal/v1/template-targets",
            Some(push),
            nodes.push_targets(node, encoded),
        ),
        case(
            &format!("{sandbox}:restore-status"),
            Some(attempt),
            nodes.restore_status(node, "sbx-1", attempt),
        ),
        case(
            &format!("{sandbox}:fence-restore"),
            Some(fence),
            nodes.fence_restore(node, "sbx-1", fence),
        ),
        case(
            &format!("POST {artifact}:release"),
            Some(release),
            nodes.release_artifact(node, "art-1", release),
        ),
        case(
            &format!("{sandbox}:cancel-create"),
            Some(cancel),
            nodes.cancel_create(node, "sbx-1", cancel),
        ),
        case(
            &format!("{sandbox}:fork-source"),
            Some(source),
            nodes.fork_source(node, "sbx-1", source),
        ),
        case(
            "POST /internal/v1/templates:prepare-startup",
            Some(prepare),
            nodes.prepare_startup(node, prepare),
        ),
        case(
            &format!("{sandbox}:publish-template"),
            Some(publish),
            nodes.publish_template(node, "sbx-1", publish),
        ),
        case(
            &format!("GET /internal/v1/operations/{}/disposition", id(9)),
            NONE,
            nodes.disposition(node, id(9)),
        ),
        case(
            "POST /internal/v1/sandboxes:materialize",
            Some(child),
            nodes.materialize(node, child),
        )
        .waits(),
        case(
            &format!("PUT {artifact}/publication"),
            Some(publication),
            nodes.start_publication(node, "art-1", publication),
        ),
        case(
            &format!("GET {artifact}/publication"),
            NONE,
            nodes.publication(node, "art-1"),
        ),
        case(
            &format!("GET /internal/v1/toolkits/builds/{}", id(9)),
            NONE,
            nodes.toolkit_build(node, id(9)),
        ),
        case(
            "POST /internal/v1/toolkits:build",
            Some(build),
            nodes.send_toolkit_build(node, build),
        ),
    ]
}

/// The API servers at `bases`.
fn api(bases: &[String], call: Duration, start: Duration) -> HttpApiServers {
    let token = Token::parse("token-of-the-migrator").unwrap();
    HttpApiServers::new(HttpClient::new(None), bases, token, call).with_start_timeout(start)
}

/// The nodes' client, and `node-b` at `base`.
fn nodes(base: &str, call: Duration, start: Duration) -> (HttpNodes, NodeTarget) {
    let tokens = NodeTokens::parse("node-a=token-of-node-a-0001 node-b=token-of-node-b-0001");
    let node = NodeTarget {
        node_id: "node-b".to_owned(),
        instance_uid: id(1),
        control_address: base.trim_start_matches("http://").to_owned(),
    };
    let client = HttpClient::new(None);
    (HttpNodes::new(client, tokens.unwrap(), call, start), node)
}

/// Each case sends its one request, with the token of `role` and nothing that it has no use for.
async fn sends(recorder: &Recorder, cases: Vec<Case<'_>>, role: &str) {
    for Case {
        line, body, call, ..
    } in cases
    {
        // The answer is `{}`, which is only read by the methods that take no more from it.
        let _ = call.await;
        let is_migration = line == "POST /internal/v1/migrations";
        let asked = Request {
            line,
            authorization: format!("Bearer {role}"),
            idempotency_key: is_migration.then(|| KEY.to_owned()),
            content_type: body.is_some().then(|| "application/json".to_owned()),
            body,
        };
        assert_eq!(recorder.take(), [asked]);
    }
}

#[tokio::test]
async fn every_call_goes_to_its_route_with_its_token_and_its_body() {
    let recorder = Recorder::new(StatusCode::OK, "{}");
    let base = recorder.serve().await;
    let api = api(std::slice::from_ref(&base), LONG, LONG);
    sends(&recorder, api_cases(&api, LONG), "token-of-the-migrator").await;
    let (nodes, node) = nodes(&base, LONG, LONG);
    sends(&recorder, node_cases(&nodes, &node), "token-of-node-b-0001").await;
}

/// The peer takes a second. Only what waits for virtual machines waits that long.
#[tokio::test]
async fn only_a_call_that_waits_for_virtual_machines_has_the_longer_deadline() {
    let mut recorder = Recorder::new(StatusCode::OK, "{}");
    recorder.after = Duration::from_secs(1);
    let base = recorder.serve().await;
    let short = Duration::from_millis(100);
    let api = api(std::slice::from_ref(&base), short, LONG);
    let (nodes, node) = nodes(&base, short, LONG);
    let cases = api_cases(&api, short).into_iter();
    for case in cases.chain(node_cases(&nodes, &node)) {
        let is_cut = matches!(case.call.await, Err(CallError::TimedOut { .. }));
        assert_eq!(is_cut, !case.waits, "{}", case.line);
    }
}

/// A server that refuses has answered: another one would do the same, or do it twice.
#[tokio::test]
async fn a_refusal_ends_the_search_for_an_api_server() {
    let refuses = Recorder::new(StatusCode::CONFLICT, REFUSAL);
    let other = Recorder::new(StatusCode::OK, "{}");
    let bases = [refuses.serve().await, other.serve().await];
    let error = api(&bases, LONG, LONG).recover("sbx-1").await.unwrap_err();
    assert_eq!(error.status(), Some(409));
    assert_eq!((refuses.take().len(), other.take().len()), (1, 0));
}

/// A create that was refused made nothing, and says when to ask again.
#[tokio::test]
async fn a_refused_create_is_an_answer_with_its_code_and_its_wait() {
    let mut refuses = Recorder::new(StatusCode::SERVICE_UNAVAILABLE, NO_ROOM);
    refuses.retry_after = Some(HeaderValue::from_static("7"));
    let other = Recorder::new(StatusCode::CREATED, "{}");
    let bases = [refuses.serve().await, other.serve().await];
    let create = WarmCreateRequest::default();
    let servers = api(&bases, LONG, LONG);
    let error = servers.create(&create).await.unwrap_err();
    assert!(error.is(InternalErrorCode::CapacityUnavailable));
    assert!(!error.unknown() && !error.is_final());
    assert_eq!(error.retry_after(), Some(Duration::from_secs(7)));
    assert!(other.take().is_empty(), "it would be a second one");
}

#[tokio::test]
async fn a_server_that_is_gone_costs_no_call() {
    let up = Recorder::new(StatusCode::OK, "{}");
    let bases = [up.serve().await, gone().await];
    let servers = api(&bases, LONG, LONG);
    for _ in 0..4 {
        servers.recover("sbx-1").await.unwrap();
    }
    assert_eq!(up.take().len(), 4);
}

#[tokio::test]
async fn a_call_that_no_api_server_answers_is_unknown() {
    let bases = [gone().await, gone().await];
    let error = api(&bases, LONG, LONG).recover("sbx-1").await.unwrap_err();
    assert!(error.unknown(), "{error:?}");
    let create = WarmCreateRequest::default();
    let error = api(&bases, LONG, LONG).create(&create).await.unwrap_err();
    assert!(error.unknown(), "it may have been made: {error:?}");
    let error = api(&[], LONG, LONG).recover("sbx-1").await.unwrap_err();
    assert!(error.unknown(), "{error:?}");
}

/// The time of a call is one, however many servers it asks.
#[tokio::test]
async fn a_server_that_hangs_uses_up_the_time_of_the_call() {
    let mut hangs = Recorder::new(StatusCode::OK, "{}");
    hangs.after = LONG;
    let bases = [hangs.serve().await, hangs.serve().await];
    let started = Instant::now();
    let within = Duration::from_millis(200);
    let error = api(&bases, within, LONG).recover("sbx-1").await;
    assert!(matches!(error, Err(CallError::TimedOut { .. })));
    assert!(started.elapsed() < LONG / 2);
    assert!(hangs.take().len() <= 1, "the second one is not asked");
}

/// The questions about one source go to one server, whose answer is still in memory there.
#[tokio::test]
async fn a_pinned_call_stays_with_its_server_and_leaves_one_that_is_gone() {
    let (first, second) = (
        Recorder::new(StatusCode::OK, "{}"),
        Recorder::new(StatusCode::OK, "{}"),
    );
    let bases = [first.serve().await, second.serve().await];
    let request = WarmResolveRequest::default();
    let servers = api(&bases, LONG, LONG);
    for (pin, asked) in [(5, (0, 3)), (4, (3, 0))] {
        for _ in 0..3 {
            let _ = servers.resolve(&request, pin).await;
        }
        assert_eq!((first.take().len(), second.take().len()), asked);
    }
    let servers = api(&[bases[0].clone(), gone().await], LONG, LONG);
    let _ = servers.resolve(&request, 5).await;
    assert_eq!(first.take().len(), 1);
}

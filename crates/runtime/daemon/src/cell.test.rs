#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use agentrun_identity::{ArtifactId, OperationId, SandboxId, TenantId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_node::PolicyReadSource;
use agentrun_node::subsystems::{ArchiveAnswer, ArchiveAttempt, ArchiveAuthority, FailedCommit};
use agentrun_vmm_simulated::SimBackend;
use axum::Json;
use axum::routing::post;
use parking_lot::Mutex;

use crate::cell::{
    MEMBERS_BACKOFF, MEMBERS_EVERY, MEMBERS_REWRITE, MembersRead, RangeMembers, members_due,
    members_pause,
};

use super::{AttemptNames, CellArchives, CellClient};

fn attempt() -> ArchiveAttempt {
    static ARTIFACT: OnceLock<ArtifactId> = OnceLock::new();
    ArchiveAttempt {
        sandbox: SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap(),
        artifact: *ARTIFACT
            .get_or_init(|| ArtifactId::new_v7(false, TenantId::parse("t0a1b2c3").unwrap())),
        tenancy: 2,
        attempt: 1,
        operation: None,
        commit_not_after_ms: 1_000,
        location: None,
        copies: Vec::new(),
        held_root: None,
        manifest_digest: None,
        handoff: None,
    }
}

#[test]
fn an_attempt_keeps_its_name_until_it_is_decided() {
    let dir = tempfile::tempdir().unwrap();
    let names = AttemptNames::under(dir.path());
    let first = names.name(&attempt()).unwrap();
    assert_eq!(
        names.name(&attempt()).unwrap(),
        first,
        "a retry names the same attempt"
    );
    assert_eq!(
        AttemptNames::under(dir.path()).name(&attempt()).unwrap(),
        first,
        "a restarted process names it alike"
    );
    names.forget(&attempt());
    assert_ne!(names.name(&attempt()).unwrap(), first);
}

#[test]
fn a_cell_url_is_http_or_https_with_an_identity() {
    assert!(CellClient::new("ftp://cell", String::new(), None, Duration::from_secs(1)).is_err());
    assert!(CellClient::new("https://cell", String::new(), None, Duration::from_secs(1)).is_err());
}

#[test]
fn an_abandon_reaches_the_cell_with_the_node_s_token_and_names_its_attempt() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let seen: Arc<Mutex<Vec<(String, serde_json::Value)>>> = Arc::default();
    let address = runtime.block_on(async {
        let seen = Arc::clone(&seen);
        let router = axum::Router::new()
            .route(
                "/internal/v1/archives:abandon",
                post({
                    let seen = Arc::clone(&seen);
                    move |headers: http::HeaderMap, Json(body): Json<serde_json::Value>| async move {
                        let token = headers
                            .get("authorization")
                            .and_then(|v| v.to_str().ok())
                            .unwrap_or_default()
                            .to_owned();
                        seen.lock().push((token, body));
                        Json(serde_json::json!({"outcome": "abandoned"}))
                    }
                }),
            )
            .route(
                "/internal/v1/archives:commit",
                post(|| async { (http::StatusCode::SERVICE_UNAVAILABLE, "busy") }),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        address
    });
    let dir = tempfile::tempdir().unwrap();
    let client = CellClient::new(
        &format!("http://{address}"),
        "node-token".into(),
        None,
        Duration::from_secs(5),
    )
    .unwrap();
    let names = AttemptNames::under(dir.path());
    let archives: CellArchives<SimBackend> = CellArchives::new(
        client,
        names.clone(),
        Arc::new(OnceLock::new()),
        runtime.handle().clone(),
    );
    assert!(archives.available());
    let id = names.name(&attempt()).unwrap();
    assert_eq!(
        archives.abandon(&attempt()).unwrap(),
        ArchiveAnswer::Abandoned
    );
    let seen = seen.lock().clone();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0, "Bearer node-token");
    assert_eq!(seen[0].1["archive_attempt_id"], serde_json::json!(id));
    assert_eq!(seen[0].1["tenancy"], "2");
    assert_ne!(
        names.name(&attempt()).unwrap(),
        id,
        "a decided attempt is forgotten"
    );
    // A commit before the node's interfaces exist is no answer; nor is a refusal of the cell.
    assert!(archives.commit(&attempt()).is_err());
}

#[test]
fn the_word_of_a_failed_commit_is_owed_until_the_cell_is_done_with_it() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let refusal = |code: &str| {
        serde_json::json!({"code": code, "message": "no", "retryable": false, "request_id": Uuid::now_v7()}).to_string()
    };
    // What the cell answers, and whether the word is still owed after it: none where the node has
    // no answer.
    let cases = [
        (204, String::new(), Some(true)),
        (404, refusal("not_found"), Some(true)),
        (409, refusal("lifecycle_conflict"), Some(true)),
        (400, refusal("invalid_request"), Some(true)),
        (403, refusal("forbidden"), Some(false)),
        (429, refusal("capacity_unavailable"), Some(false)),
        (409, refusal("node_registration_required"), None),
        (503, "busy".to_owned(), None),
        (500, String::new(), None),
    ];
    for (status, body, done) in cases {
        let answer = (http::StatusCode::from_u16(status).unwrap(), body);
        let address = runtime.block_on(async {
            let router = axum::Router::new().route(
                "/internal/v1/archives:fail",
                post(move || async move { answer }),
            );
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            tokio::spawn(async move { axum::serve(listener, router).await });
            address
        });
        let dir = tempfile::tempdir().unwrap();
        let cell = format!("http://{address}");
        let bound = Duration::from_secs(5);
        let client = CellClient::new(&cell, "node-token".into(), None, bound).unwrap();
        let archives: CellArchives<SimBackend> = CellArchives::new(
            client,
            AttemptNames::under(dir.path()),
            Arc::new(OnceLock::new()),
            runtime.handle().clone(),
        );
        let heard = archives.fail(&FailedCommit {
            operation: OperationId::from_uuid(Uuid::now_v7()),
            sandbox: attempt().sandbox,
            reason: "publication_failed".to_owned(),
            outcome: None,
        });
        assert_eq!(heard.ok(), done, "{status}");
    }
}

#[test]
fn a_registration_waits_a_beat_doubling_to_its_cap_less_a_spread() {
    use super::backoff;
    let beat = Duration::from_secs(5);
    assert_eq!(backoff(beat, 1, 0), Duration::from_secs(5));
    assert_eq!(backoff(beat, 2, 0), Duration::from_secs(10));
    assert_eq!(backoff(beat, 3, 0), Duration::from_secs(20));
    assert_eq!(backoff(beat, 9, 0), Duration::from_secs(30));
    assert_eq!(
        backoff(Duration::from_secs(60), 9, 0),
        Duration::from_secs(60)
    );
    assert_eq!(backoff(beat, 1, 19), Duration::from_millis(4_050));
}

#[test]
fn the_fact_streams_cover_a_rolling_update_of_the_consumers() {
    assert_eq!(super::fact_streams(3), 14);
    assert_eq!(super::fact_streams(1), 10);
    assert_eq!(super::fact_streams(8), 28);
}

#[test]
fn the_cell_reaches_the_node_at_its_advertised_addresses() {
    let mut configuration = agentrun_node_config::NodeConfiguration::default();
    let control: std::net::SocketAddr = "127.0.0.1:7001".parse().unwrap();
    let facts: std::net::SocketAddr = "127.0.0.1:7003".parse().unwrap();
    let bound = super::node_addresses(&configuration, control, Some(facts));
    assert_eq!(bound.control, "http://127.0.0.1:7001");
    assert_eq!(bound.fact.as_deref(), Some("127.0.0.1:7003"));
    assert_eq!(bound.data_plane, "http://127.0.0.1:8443");
    configuration.api.advertise = Some("node-a.cell:7001".into());
    configuration.api.transport = agentrun_node_config::Transport::Tls;
    configuration.node.fact_advertise = Some("node-a.cell:7003".into());
    let advertised = super::node_addresses(&configuration, control, Some(facts));
    assert_eq!(advertised.control, "https://node-a.cell:7001");
    assert_eq!(advertised.fact.as_deref(), Some("node-a.cell:7003"));
}

#[test]
fn only_the_typed_answer_asks_for_a_registration_again() {
    let body = serde_json::to_vec(&internal::InternalError {
        code: internal::InternalErrorCode::NodeRegistrationRequired,
        message: "register".into(),
        public_detail: None,
        retryable: true,
        request_id: Uuid::now_v7(),
    })
    .unwrap();
    assert!(super::registration_required(
        http::StatusCode::CONFLICT,
        &body
    ));
    assert!(!super::registration_required(http::StatusCode::OK, &body));
    assert!(!super::registration_required(
        http::StatusCode::BAD_GATEWAY,
        b"gateway"
    ));
}

fn policy_document(cidr: &str) -> internal::NetworkPolicyDocument {
    serde_json::from_value(serde_json::json!({
        "allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": [cidr]}]},
        "deny": []
    }))
    .unwrap()
}

/// A cell that answers policy syncs and content reads of one tenant: its sync answers the
/// bare catalog first, then the node's form; every call is counted.
fn policy_cell(
    tenant: TenantId,
) -> (
    tokio::runtime::Runtime,
    std::net::SocketAddr,
    Arc<Mutex<Vec<String>>>,
    String,
) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let calls: Arc<Mutex<Vec<String>>> = Arc::default();
    let document = policy_document("10.0.0.0/8");
    let digest = agentrun_node::policies::canonical(&document)
        .unwrap()
        .digest()
        .to_string();
    let metadata = internal::NetworkPolicyMetadata {
        tenant_id: tenant.to_string(),
        reference: internal::NetworkPolicyReference {
            policy_id: "egress".into(),
            version: "v1".into(),
        },
        content_digest: digest.clone(),
        state: internal::NetworkPolicyVersionState::Active,
        revision: 1,
        catalog_epoch: Uuid::default(),
    };
    let address = runtime.block_on(async {
        let sync_calls = Arc::clone(&calls);
        let content_calls = Arc::clone(&calls);
        let document = document.clone();
        let router = axum::Router::new()
            .route(
                "/internal/v1/nodes/network-policy-catalog:sync",
                post(
                    move |Json(request): Json<internal::NetworkPolicySyncRequest>| {
                        let calls = Arc::clone(&sync_calls);
                        let metadata = metadata.clone();
                        async move {
                            let first = {
                                let mut calls = calls.lock();
                                calls.push(format!("sync {}", request.cursor.is_some()));
                                calls.iter().filter(|call| call.starts_with("sync")).count() == 1
                            };
                            let catalog = internal::NetworkPolicySyncResponse {
                                cursor: internal::NetworkPolicyCursor {
                                    tenant_id: request.tenant_id.clone(),
                                    epoch: Uuid::default(),
                                    mode: internal::NetworkPolicySyncMode::Changes,
                                    after: 1,
                                    watermark: 1,
                                },
                                has_more: false,
                                reset: request.cursor.is_none(),
                                changes: vec![metadata],
                                required: Vec::new(),
                                missing: Vec::new(),
                            };
                            let value = if first {
                                serde_json::to_value(catalog).unwrap()
                            } else {
                                serde_json::to_value(internal::NodeNetworkPolicySyncResponse {
                                    catalog,
                                    mandatory_epoch: 4,
                                    revoked: false,
                                    ceiling: None,
                                })
                                .unwrap()
                            };
                            Json(value)
                        }
                    },
                ),
            )
            .route(
                "/internal/v1/nodes/network-policy-content:read",
                post(
                    move |Json(request): Json<internal::NetworkPolicyContentRequest>| {
                        let calls = Arc::clone(&content_calls);
                        let document = document.clone();
                        async move {
                            calls.lock().push(format!("content {}", request.digest));
                            Json(document)
                        }
                    },
                ),
            );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        address
    });
    (runtime, address, calls, digest)
}

/// The policy documents read from `source` so far; other tests of the process read some too.
fn policy_reads(source: PolicyReadSource) -> u64 {
    agentrun_node::METRICS
        .network_policy_content_reads_total
        .get(source)
}

#[test]
fn a_hint_synchronizes_its_tenant_and_fetches_the_content_it_lacks() {
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let (runtime, address, calls, digest) = policy_cell(tenant);
    let client = CellClient::new(
        &format!("http://{address}"),
        "node-token".into(),
        None,
        Duration::from_secs(5),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (catalog, _) = agentrun_node::policies::PolicyCatalog::open(dir.path()).unwrap();
    let registration = Arc::new(super::Registration::default());
    let reference = internal::NetworkPolicyReference {
        policy_id: "egress".into(),
        version: "v1".into(),
    };
    catalog.hint(tenant, vec![reference.clone()]).unwrap();
    let read = policy_reads(PolicyReadSource::Catalog);
    let report = runtime.block_on(super::policy_pass(&catalog, &client, &registration));
    assert_eq!(report.hinted, 1, "{report:?}");
    assert!(policy_reads(PolicyReadSource::Catalog) > read);
    assert!(catalog.pinned(&tenant, &reference).is_some());
    assert_eq!(
        catalog.content_of(&digest).unwrap().digest().to_string(),
        digest
    );
    // The next pass visits the tenant from its cursor, keeps what the first fetched, and reads
    // the node's form of the answer.
    let report = runtime.block_on(super::policy_pass(&catalog, &client, &registration));
    assert_eq!(report.visited, 1, "{report:?}");
    assert!(report.persisted >= 2, "{report:?}");
    assert_eq!(catalog.scope(&tenant).unwrap().mandatory_epoch, 4);
    let calls = calls.lock().clone();
    assert_eq!(
        calls,
        vec![
            "sync false".to_owned(),
            format!("content {digest}"),
            "sync true".to_owned()
        ]
    );
    let (reopened, _) = agentrun_node::policies::PolicyCatalog::open(dir.path()).unwrap();
    assert!(reopened.pinned(&tenant, &reference).is_some());
}

#[test]
fn a_restore_s_inline_policy_is_read_from_the_cell_and_checked_against_its_digest() {
    use agentrun_node_api::PolicySync as _;
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let (runtime, address, calls, digest) = policy_cell(tenant);
    let client = CellClient::new(
        &format!("http://{address}"),
        "node-token".into(),
        None,
        Duration::from_secs(5),
    )
    .unwrap();
    let catalog = agentrun_node::policies::PolicyCatalog::in_memory();
    let sync = super::CellPolicySync::new(
        catalog.clone(),
        client,
        Arc::new(super::Registration::default()),
    );
    runtime.block_on(async {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        let read = policy_reads(PolicyReadSource::ControlPlane);
        sync.content(tenant, &digest, deadline).await.unwrap();
        assert!(policy_reads(PolicyReadSource::ControlPlane) > read);
        assert!(catalog.content_of(&digest).is_some());
        // The cell answers this document whatever is asked: another digest's is refused.
        let other = agentrun_node::policies::canonical(&policy_document("192.168.0.0/16"))
            .unwrap()
            .digest()
            .to_string();
        sync.content(tenant, &other, deadline).await.unwrap_err();
        assert!(catalog.content_of(&other).is_none());
        assert_eq!(calls.lock().len(), 2);
    });
}

#[test]
fn a_failed_hint_waits_again_and_a_registration_required_answer_is_heard() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let address = runtime.block_on(async {
        let router = axum::Router::new().route(
            "/internal/v1/nodes/network-policy-catalog:sync",
            post(|| async {
                (
                    http::StatusCode::CONFLICT,
                    Json(internal::InternalError {
                        code: internal::InternalErrorCode::NodeRegistrationRequired,
                        message: "register first".into(),
                        public_detail: None,
                        retryable: true,
                        request_id: Uuid::now_v7(),
                    }),
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        address
    });
    let client = CellClient::new(
        &format!("http://{address}"),
        String::new(),
        None,
        Duration::from_secs(5),
    )
    .unwrap();
    let catalog = agentrun_node::policies::PolicyCatalog::in_memory();
    let registration = Arc::new(super::Registration::default());
    registration.accept(None);
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    catalog.hint(tenant, Vec::new()).unwrap();
    let report = runtime.block_on(super::policy_pass(&catalog, &client, &registration));
    assert_eq!(report.requeued, 1, "{report:?}");
    assert_eq!(catalog.queued_hints(), 1);
    assert!(!registration.is_registered());
}

#[test]
fn an_archive_call_answered_registration_required_registers_the_node_again() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let address = runtime.block_on(async {
        let router = axum::Router::new().route(
            "/internal/v1/archives:abandon",
            post(|| async {
                (
                    http::StatusCode::CONFLICT,
                    Json(serde_json::json!({
                        "code": "node_registration_required",
                        "message": "register first",
                        "retryable": false,
                        "request_id": Uuid::now_v7(),
                    })),
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        address
    });
    let dir = tempfile::tempdir().unwrap();
    let registration = Arc::new(super::Registration::default());
    let client = CellClient::new(
        &format!("http://{address}"),
        "node-token".into(),
        None,
        Duration::from_secs(5),
    )
    .unwrap()
    .with_registration(Arc::clone(&registration));
    // The link registered once; the archive calls share its client.
    registration.accept(None);
    assert!(registration.is_registered());
    let archives: CellArchives<SimBackend> = CellArchives::new(
        client.clone(),
        AttemptNames::under(dir.path()),
        Arc::new(OnceLock::new()),
        runtime.handle().clone(),
    );
    assert!(
        archives.abandon(&attempt()).is_err(),
        "a refusal is no answer"
    );
    assert!(
        !registration.is_registered(),
        "the cell's answer drops the node back to registering"
    );
    assert!(Arc::ptr_eq(client.registration().unwrap(), &registration));
}

#[test]
fn the_peer_endpoint_is_read_from_its_record_at_the_advertised_host() {
    let dir = tempfile::tempdir().unwrap();
    let record = dir.path().join("remote.peer-endpoint.json");
    assert!(super::peer_endpoint(&record, "https://10.1.2.3:8443").is_none());
    std::fs::write(
        &record,
        serde_json::to_vec(&serde_json::json!({
            "endpoint": "ab".repeat(32),
            "bound": "0.0.0.0:7443",
        }))
        .unwrap(),
    )
    .unwrap();
    let stated = super::peer_endpoint(&record, "https://10.1.2.3:8443").unwrap();
    assert_eq!(stated.endpoint_id, "ab".repeat(32));
    assert_eq!(stated.direct_addresses, vec!["10.1.2.3:7443".to_owned()]);
    // An advertised name is no address a peer dials. The key is stated all the same: a provider
    // serves only the members it knows, and this node reads from its peers though none reads from it.
    let reader = super::peer_endpoint(&record, "https://node-a.example:8443").unwrap();
    assert_eq!(reader.endpoint_id, "ab".repeat(32));
    assert!(reader.direct_addresses.is_empty());
    std::fs::write(
        &record,
        serde_json::to_vec(&serde_json::json!({
            "endpoint": "cd".repeat(32),
            "bound": "192.168.0.9:7000",
        }))
        .unwrap(),
    )
    .unwrap();
    let bound = super::peer_endpoint(&record, "").unwrap();
    assert_eq!(bound.direct_addresses, vec!["192.168.0.9:7000".to_owned()]);
}

#[test]
fn the_members_are_read_every_two_seconds_and_written_when_they_change() {
    assert_eq!(MEMBERS_EVERY, std::time::Duration::from_secs(2));
    // Unix seconds; the cell gives each entry 120 s.
    let now = 1_000_000;
    let expiry = now + 120;
    let one = vec![("e1".to_owned(), "n1".to_owned())];
    let two = vec![
        ("e1".to_owned(), "n1".to_owned()),
        ("e2".to_owned(), "n2".to_owned()),
    ];
    // Nothing written yet: the first complete read is written.
    assert!(members_due(None, &one, now));
    // The same members soon after: nothing to write.
    assert!(!members_due(Some((one.as_slice(), expiry)), &one, now + 2));
    // A member joined: written at once.
    assert!(members_due(Some((one.as_slice(), expiry)), &two, now + 2));
    // The same members, their entries near their expiry: written again.
    let ahead = MEMBERS_REWRITE.as_secs();
    assert!(!members_due(
        Some((one.as_slice(), expiry)),
        &one,
        expiry - ahead - 1
    ));
    assert!(members_due(
        Some((one.as_slice(), expiry)),
        &one,
        expiry - ahead
    ));
    // The wall clock stepped past the written entries (a host that slept): written at once,
    // not a minute of monotonic time later.
    assert!(members_due(Some((one.as_slice(), expiry)), &one, now + 600));
}

fn members_page(
    generation: &str,
    names: &[&str],
    expire_at: u64,
) -> internal::RangeDiscoveryResponse {
    internal::RangeDiscoveryResponse {
        members: names
            .iter()
            .map(|name| internal::RangePeerMember {
                identity: internal::ArtifactProviderIdentity {
                    node_instance_key: format!("{name}/1"),
                    endpoint_id: format!("endpoint-{name}"),
                },
                expires_at_unix_seconds: expire_at,
            })
            .collect(),
        members_generation: generation.to_owned(),
        members_expire_at_unix_seconds: expire_at,
        next_member_cursor: None,
        interests: Vec::new(),
    }
}

fn read_of(held: &RangeMembers, pages: &[internal::RangeDiscoveryResponse]) -> MembersRead {
    let mut read = MembersRead::default();
    for page in pages {
        read.page(held.generation(), page);
    }
    read
}

#[test]
fn members_that_did_not_change_are_renewed_without_being_listed_again() {
    let mut held = RangeMembers::default();
    let read = read_of(
        &held,
        &[
            members_page("g1", &["b"], 1_120),
            members_page("g1", &["a"], 1_121),
        ],
    );
    let record = held.take(read, 1_000).unwrap();
    assert_eq!(record["members"][0]["node_instance"], "a/1");
    assert_eq!(record["members"][1]["endpoint"], "endpoint-b");
    // The page that expires first decides.
    assert_eq!(record["members"][1]["expires_at"], 1_120);
    assert_eq!(held.generation(), Some("g1"));

    // The same generation lists nobody, and nothing is written until the record comes near its end.
    let read = read_of(&held, &[members_page("g1", &[], 1_122)]);
    assert!(held.take(read, 1_002).is_none());
    let read = read_of(&held, &[members_page("g1", &[], 1_185)]);
    let renewed = held.take(read, 1_065).unwrap();
    assert_eq!(renewed["members"].as_array().unwrap().len(), 2);
    assert_eq!(renewed["members"][0]["expires_at"], 1_185);

    // A record that was not written is written by the next read.
    held.not_written();
    let read = read_of(&held, &[members_page("g1", &[], 1_190)]);
    assert!(held.take(read, 1_070).is_some());

    // A cell with no member left lists nobody either, under another name.
    let read = read_of(&held, &[members_page("g2", &[], 1_200)]);
    let emptied = held.take(read, 1_080).unwrap();
    assert_eq!(emptied["members"], serde_json::json!([]));
}

#[test]
fn pages_of_two_generations_are_used_and_the_next_read_is_whole() {
    let mut held = RangeMembers::default();
    let read = read_of(
        &held,
        &[
            members_page("g1", &["a"], 1_120),
            members_page("g2", &["b"], 1_120),
        ],
    );
    assert!(held.take(read, 1_000).is_some());
    assert_eq!(held.generation(), None);
}

#[test]
fn a_cell_that_does_not_answer_is_asked_less_often() {
    let within = |pause: std::time::Duration, around: std::time::Duration| {
        pause >= around.mul_f64(0.9) && pause <= around.mul_f64(1.1)
    };
    assert!(within(members_pause(0), MEMBERS_EVERY));
    assert!(within(members_pause(2), MEMBERS_EVERY * 4));
    assert!(within(members_pause(9), MEMBERS_BACKOFF));
    assert!(within(members_pause(u32::MAX), MEMBERS_BACKOFF));
}

#[test]
fn a_handoff_round_reaches_the_cell_and_answers_the_target_s_fetch() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let seen: Arc<Mutex<Vec<serde_json::Value>>> = Arc::default();
    let address = runtime.block_on(async {
        let seen = Arc::clone(&seen);
        let router = axum::Router::new().route(
            "/internal/v1/archives:handoff-round",
            post(move |Json(body): Json<serde_json::Value>| async move {
                let refuse = body["round"] == 2;
                seen.lock().push(body);
                // The target fetches within the call.
                tokio::time::sleep(Duration::from_millis(300)).await;
                if refuse {
                    return (
                        http::StatusCode::CONFLICT,
                        Json(serde_json::json!({"code": "conflict"})),
                    );
                }
                (
                    http::StatusCode::OK,
                    Json(serde_json::json!({"objects": 3, "bytes": 8192, "fetched_bytes": 4096})),
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        address
    });
    let dir = tempfile::tempdir().unwrap();
    let client = CellClient::new(
        &format!("http://{address}"),
        "node-token".into(),
        None,
        // The bound of the short calls, which a round is none of.
        Duration::from_millis(50),
    )
    .unwrap();
    let archives: CellArchives<SimBackend> = CellArchives::new(
        client,
        AttemptNames::under(dir.path()),
        Arc::new(OnceLock::new()),
        runtime.handle().clone(),
    );
    let chain = agentrun_identity::ContentDigest::of_bytes(b"chain");
    let mut round = agentrun_node::subsystems::HandoffRound {
        migration: agentrun_identity::Uuid::from_bytes([7; 16]),
        sandbox: attempt().sandbox,
        artifact: attempt().artifact,
        round: 1,
        memory_chain: chain,
        rootfs_chain: Some(chain),
        rootfs_base: Some(agentrun_node::ChainBase {
            layers: 2,
            image: agentrun_identity::ObjectDigest::of_bytes(b"image"),
            size: 1 << 30,
        }),
        rootfs_drive: Some(1),
        deadline_ms: super::now_ms() + 10_000,
    };
    let fetched = archives.handoff_round(&round).unwrap();
    assert_eq!(
        (fetched.objects, fetched.bytes, fetched.fetched_bytes),
        (3, 8192, 4096)
    );
    // A refusal is a round the target did not take.
    round.round = 2;
    assert!(archives.handoff_round(&round).is_err());
    let seen = seen.lock().clone();
    assert_eq!(seen[0]["memory_chain"], chain.to_string());
    assert_eq!(seen[0]["round"], 1);
    assert_eq!(seen[0]["deadline_at"], round.deadline_ms);
    assert_eq!(seen[0]["sandbox_id"], attempt().sandbox.to_string());
    let base = serde_json::json!({
        "layers": 2,
        "image": agentrun_identity::ObjectDigest::of_bytes(b"image").to_string(),
        "image_size": 1 << 30,
    });
    assert_eq!(seen[0]["rootfs_base"], base);
    assert_eq!(seen[0]["rootfs_drive"], 1);
}

#[test]
fn a_handoff_s_commit_may_outlast_the_client_s_own_bound() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        // The target imports the closure within the call.
        let importing = post(|| async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            Json(serde_json::json!({}))
        });
        let router = axum::Router::new().route("/commit", importing);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await });
        let bound = Duration::from_millis(50);
        let client =
            CellClient::new(&format!("http://{address}"), "t".into(), None, bound).unwrap();
        let body = serde_json::json!({});
        assert!(client.post("/commit", &body).await.is_err());
        let within = Duration::from_secs(30);
        let (status, _) = client.post_within("/commit", &body, within).await.unwrap();
        assert!(status.is_success());
    });
    // The time left of an attempt, and none once its deadline passed.
    assert_eq!(super::until(1_000), Duration::ZERO);
    let left = super::until(super::now_ms() + 20_000);
    assert!(left > Duration::from_secs(15) && left <= Duration::from_secs(20));
}

#[test]
fn the_recorded_interests_are_posted_by_their_kind_and_the_answer_written_as_hints() {
    use agentrun_identity::{ArtifactId, ObjectDigest};
    use agentrun_node_channel::records::discovery::{INTERESTS_RECORD, Interest, InterestsRecord};

    let dir = tempfile::tempdir().unwrap();
    assert!(crate::cell::posted_interests(dir.path()).is_empty());
    let digest = ObjectDigest::of_bytes(b"manifest");
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let artifact = ArtifactId::new_v7(false, tenant);
    let interest = |blob: &str, tenant: Option<TenantId>| Interest {
        digest,
        publication_root: false,
        blob_document: false,
        blob: blob.to_owned(),
        tenant,
        artifact_id: Some(artifact),
    };
    let record = InterestsRecord {
        interests: vec![
            interest("sha256:blob", Some(tenant)),
            interest("", Some(tenant)),
            interest("sha256:other", None),
            Interest {
                publication_root: true,
                ..interest("roots/r", Some(tenant))
            },
            Interest {
                publication_root: true,
                ..interest("roots/none", None)
            },
            Interest {
                blob_document: true,
                artifact_id: None,
                ..interest("sha256:document", None)
            },
        ],
    };
    std::fs::write(
        dir.path().join(INTERESTS_RECORD),
        serde_json::to_vec(&record).unwrap(),
    )
    .unwrap();
    let posted = crate::cell::posted_interests(dir.path());
    let hex: String = digest
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    // An interest with no blob, or a manifest's or a root's with no tenant, is not posted.
    assert_eq!(posted.len(), 3);
    assert_eq!(posted[0].manifest_digest, hex);
    assert_eq!(posted[0].tenant_id, Some(tenant.to_string()));
    assert_eq!(posted[0].artifact_id, Some(artifact.to_string()));
    assert!(!posted[0].publication_root && !posted[0].blob_document);
    assert!(posted[1].publication_root && !posted[1].blob_document);
    assert_eq!(posted[1].artifact_id, Some(artifact.to_string()));
    // A document's names no artifact and no tenant.
    assert!(posted[2].blob_document && !posted[2].publication_root);
    assert_eq!(
        (posted[2].artifact_id.clone(), posted[2].tenant_id.clone()),
        (None, None)
    );

    let hint = internal::RangeProviderHint {
        identity: internal::ArtifactProviderIdentity {
            node_instance_key: "node/instance".to_owned(),
            endpoint_id: "e".repeat(64),
        },
        direct_addresses: vec!["10.0.0.2:7000".to_owned()],
        generation: "1".to_owned(),
        sequence: "2".to_owned(),
        available_read_permits: 3,
        available_buffer_bytes: 4,
        expires_at_unix_seconds: 99,
    };
    let covered = vec![
        internal::RangeDiscoveryCoverage {
            publication_root: false,
            blob_document: false,
            manifest_digest: hex.clone(),
            providers: vec![hint],
            partial: true,
        },
        internal::RangeDiscoveryCoverage {
            publication_root: false,
            blob_document: false,
            manifest_digest: "0".repeat(64),
            providers: Vec::new(),
            partial: true,
        },
    ];
    let written = crate::cell::hints_record(&covered);
    assert_eq!(
        written["manifests"][hex.as_str()][0]["endpoint"],
        "e".repeat(64)
    );
    assert_eq!(written["manifests"][hex.as_str()][0]["expires_at"], 99);
    assert!(written["manifests"].get("0".repeat(64)).is_none());
}

/// A digest just noted is asked about at once, not at the next round. The wake is an inotify watch,
/// which only Linux has.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn a_digest_just_noted_is_asked_about_at_once() {
    use agentrun_identity::ObjectDigest;
    use agentrun_node_channel::records::discovery::{
        INTERESTS_RECORD, Interest, InterestsRecord, POLICY_RECORD, Policy,
    };

    let (asked, mut asks) = tokio::sync::mpsc::unbounded_channel();
    let discover = post(
        move |Json(request): Json<internal::RangeDiscoveryRequest>| {
            let asked = asked.clone();
            async move {
                let digests: Vec<String> = (request.interests.into_iter())
                    .map(|interest| interest.manifest_digest)
                    .collect();
                asked.send((tokio::time::Instant::now(), digests)).unwrap();
                Json(members_page("g1", &["a"], 4_000_000_000))
            }
        },
    );
    let router = axum::Router::new().route("/internal/v1/artifacts/ranges:discover", discover);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await });
    let client = CellClient::new(
        &format!("http://{address}"),
        "t".into(),
        None,
        Duration::from_secs(5),
    )
    .unwrap();

    let dir = tempfile::tempdir().unwrap();
    let endpoint = agentrun_node_api::PeerEndpointSource::new(|| {
        Some(internal::NodePeerEndpoint {
            endpoint_id: "ab".repeat(32),
            ..Default::default()
        })
    });
    let stop = tokio_util::sync::CancellationToken::new();
    let policy = || -> Option<Policy> {
        let bytes = std::fs::read(dir.path().join(POLICY_RECORD)).ok()?;
        serde_json::from_slice(&bytes).ok()
    };
    let stands = Arc::new(Mutex::new(Policy::default()));
    let said = Arc::clone(&stands);
    let keeping = tokio::spawn(crate::cell::keep_members(
        client,
        endpoint,
        move || *said.lock(),
        dir.path().join("remote.range-members.json"),
        stop.clone(),
    ));
    let within = Duration::from_secs(10);
    let (first, digests) = tokio::time::timeout(within, asks.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(digests.is_empty());
    assert_eq!(policy(), Some(Policy::default()));
    // The operator drains the node: the next round tells its remote process.
    let (leaving, draining) = (true, false);
    *stands.lock() = Policy { leaving, draining };

    // Past the least time between two asks, and well before the next round.
    tokio::time::sleep_until(first + crate::cell::INTERESTS_APART).await;
    let digest = ObjectDigest::of_bytes(b"document");
    let record = InterestsRecord {
        interests: vec![Interest {
            digest,
            publication_root: false,
            blob_document: true,
            blob: "objects/d".to_owned(),
            tenant: None,
            artifact_id: None,
        }],
    };
    let noted_at = tokio::time::Instant::now();
    agentrun_remote::records::store(&dir.path().join(INTERESTS_RECORD), &record).unwrap();
    let (asked_at, digests) = tokio::time::timeout(within, asks.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(digests.len(), 1);
    assert!(
        asked_at < noted_at + MEMBERS_EVERY / 2,
        "asked {:?} after it was noted",
        asked_at - noted_at
    );
    assert_eq!(policy(), Some(Policy { leaving, draining }));
    let draining = true;
    *stands.lock() = Policy { leaving, draining };
    tokio::time::timeout(within, asks.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(policy(), Some(Policy { leaving, draining }));
    stop.cancel();
    keeping.await.unwrap();
}

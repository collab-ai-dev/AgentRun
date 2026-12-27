#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::{TenantId, Uuid};
use agentrun_internal_api::models as internal;
use serde_json::json;

use super::*;

fn tenant() -> TenantId {
    TenantId::parse("t0a1b2c3").unwrap()
}

fn document(cidr: &str) -> internal::NetworkPolicyDocument {
    serde_json::from_value(json!({
        "allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": [cidr]}]},
        "deny": []
    }))
    .unwrap()
}

fn digest(document: &internal::NetworkPolicyDocument) -> String {
    let bytes = serde_json::to_vec(document).unwrap();
    CanonicalPolicy::from_json(&bytes)
        .unwrap()
        .digest()
        .to_string()
}

fn reference(policy: &str, version: &str) -> internal::NetworkPolicyReference {
    internal::NetworkPolicyReference {
        policy_id: policy.into(),
        version: version.into(),
    }
}

fn metadata(
    policy: &str,
    version: &str,
    digest: &str,
    state: internal::NetworkPolicyVersionState,
    revision: u64,
) -> internal::NetworkPolicyMetadata {
    internal::NetworkPolicyMetadata {
        tenant_id: tenant().to_string(),
        reference: reference(policy, version),
        content_digest: digest.into(),
        state,
        revision,
        catalog_epoch: Uuid::default(),
    }
}

fn cursor(mode: internal::NetworkPolicySyncMode, after: u64) -> internal::NetworkPolicyCursor {
    internal::NetworkPolicyCursor {
        tenant_id: tenant().to_string(),
        epoch: Uuid::default(),
        mode,
        after,
        watermark: after,
    }
}

fn answer(
    changes: Vec<internal::NetworkPolicyMetadata>,
    required: Vec<internal::NetworkPolicyRecord>,
    reset: bool,
    has_more: bool,
) -> internal::NodeNetworkPolicySyncResponse {
    internal::NodeNetworkPolicySyncResponse {
        catalog: internal::NetworkPolicySyncResponse {
            cursor: cursor(internal::NetworkPolicySyncMode::Changes, 2),
            has_more,
            reset,
            changes,
            required,
            missing: Vec::new(),
        },
        mandatory_epoch: 3,
        revoked: false,
        ceiling: None,
    }
}

/// Applies `answer` as the answer of the call the catalog makes now, for what it requires.
fn apply(
    catalog: &PolicyCatalog,
    tenant: &TenantId,
    answer: &internal::NodeNetworkPolicySyncResponse,
) -> Result<Applied> {
    let required = &answer.catalog.required;
    let asked: Vec<_> = required
        .iter()
        .map(|r| r.metadata.reference.clone())
        .collect();
    catalog.apply_sync(tenant, &catalog.sync_request(tenant, &asked), answer)
}

#[test]
fn a_sync_names_versions_and_a_required_document_becomes_content() {
    let catalog = PolicyCatalog::in_memory();
    let egress = document("10.0.0.0/8");
    let egress_digest = digest(&egress);
    let other = document("192.168.0.0/16");
    let other_digest = digest(&other);
    let request = catalog.sync_request(&tenant(), &[reference("egress", "v1")]);
    assert!(request.cursor.is_none(), "a first sync starts a baseline");
    assert_eq!(request.limit, SYNC_LIMIT);
    let applied = catalog
        .apply_sync(
            &tenant(),
            &request,
            &answer(
                vec![metadata(
                    "other",
                    "v1",
                    &other_digest,
                    internal::NetworkPolicyVersionState::Active,
                    1,
                )],
                vec![internal::NetworkPolicyRecord {
                    metadata: metadata(
                        "egress",
                        "v1",
                        &egress_digest,
                        internal::NetworkPolicyVersionState::Active,
                        2,
                    ),
                    document: egress.clone(),
                }],
                true,
                false,
            ),
        )
        .unwrap();
    assert!(applied.reset && !applied.has_more);
    let scope = catalog.scope(&tenant()).unwrap();
    assert_eq!(scope.versions, 2);
    assert_eq!(scope.mandatory_epoch, 3);
    assert!(scope.synchronized);
    assert!(
        catalog
            .pinned(&tenant(), &reference("egress", "v1"))
            .is_some()
    );
    assert!(
        catalog
            .pinned(&tenant(), &reference("other", "v1"))
            .is_none(),
        "a version known without its content is not prepared"
    );
    assert_eq!(
        catalog.missing_contents(&tenant(), 16),
        vec![other_digest.clone()]
    );
    catalog.insert_document(&other_digest, &other).unwrap();
    assert!(catalog.missing_contents(&tenant(), 16).is_empty());
    assert_eq!(
        catalog
            .resolve(
                &tenant(),
                &[reference("egress", "v1"), reference("other", "v1")]
            )
            .unwrap()
            .len(),
        2
    );
    let next = catalog.sync_request(&tenant(), &[]);
    assert_eq!(
        next.cursor.unwrap().mode,
        internal::NetworkPolicySyncMode::Changes,
        "the next sync continues from the cursor"
    );
    // A document sent under another digest is refused.
    assert!(catalog.insert_document(&other_digest, &egress).is_err());
}

#[test]
fn a_revoked_version_or_tenant_binds_nothing_and_the_epoch_never_moves_back() {
    let catalog = PolicyCatalog::in_memory();
    let egress = document("10.0.0.0/8");
    let egress_digest = digest(&egress);
    let mut first = answer(
        Vec::new(),
        vec![internal::NetworkPolicyRecord {
            metadata: metadata(
                "egress",
                "v1",
                &egress_digest,
                internal::NetworkPolicyVersionState::Active,
                1,
            ),
            document: egress.clone(),
        }],
        true,
        false,
    );
    first.mandatory_epoch = 7;
    apply(&catalog, &tenant(), &first).unwrap();
    let mut revoked = answer(
        vec![metadata(
            "egress",
            "v1",
            &egress_digest,
            internal::NetworkPolicyVersionState::Revoked,
            4,
        )],
        Vec::new(),
        false,
        false,
    );
    revoked.mandatory_epoch = 2;
    apply(&catalog, &tenant(), &revoked).unwrap();
    assert_eq!(catalog.scope(&tenant()).unwrap().mandatory_epoch, 7);
    assert!(
        catalog
            .pinned(&tenant(), &reference("egress", "v1"))
            .is_none()
    );
    // An older revision of a version held changes nothing.
    apply(
        &catalog,
        &tenant(),
        &answer(
            vec![metadata(
                "egress",
                "v1",
                &egress_digest,
                internal::NetworkPolicyVersionState::Active,
                3,
            )],
            Vec::new(),
            false,
            false,
        ),
    )
    .unwrap();
    assert!(
        !catalog
            .version(&tenant(), "egress", "v1")
            .unwrap()
            .keeps_bindings()
    );
    let mut whole = answer(Vec::new(), Vec::new(), false, false);
    whole.revoked = true;
    apply(&catalog, &tenant(), &whole).unwrap();
    assert!(catalog.resolve(&tenant(), &[]).is_err());
}

#[test]
fn an_answer_of_another_tenant_is_refused() {
    let catalog = PolicyCatalog::in_memory();
    let mut wrong = answer(Vec::new(), Vec::new(), true, false);
    wrong.catalog.cursor.tenant_id = "t9z9z9z9".into();
    assert!(apply(&catalog, &tenant(), &wrong).is_err());
    assert!(catalog.scope(&tenant()).is_none());
}

#[test]
fn a_newer_hint_replaces_an_older_and_a_failed_one_is_queued_again() {
    let catalog = PolicyCatalog::in_memory();
    catalog.hint(tenant(), vec![reference("a", "v1")]).unwrap();
    catalog.hint(tenant(), vec![reference("a", "v2")]).unwrap();
    assert_eq!(catalog.queued_hints(), 1);
    let mut taken = catalog.take_hints(HINTS_PER_PASS);
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0].required, vec![reference("a", "v2")]);
    let failed = taken.remove(0);
    catalog.requeue(failed.clone());
    assert_eq!(catalog.queued_hints(), 1, "a failed hint waits again");
    let again = catalog.take_hints(HINTS_PER_PASS).remove(0);
    catalog.hint(tenant(), vec![reference("a", "v3")]).unwrap();
    catalog.requeue(again);
    let newest = catalog.take_hints(HINTS_PER_PASS);
    assert_eq!(
        newest[0].required,
        vec![reference("a", "v3")],
        "a newer hint wins over a failed older one"
    );
}

#[test]
fn the_hint_queue_refuses_a_new_tenant_past_its_bound() {
    let catalog = PolicyCatalog::in_memory();
    for value in 0..MAX_QUEUED_TENANTS {
        let tenant = TenantId::from_value(u64::try_from(value).unwrap() + 1).unwrap();
        catalog.hint(tenant, Vec::new()).unwrap();
    }
    let first = TenantId::from_value(1).unwrap();
    assert!(catalog.hint(first, vec![reference("a", "v1")]).is_ok());
    let past = TenantId::from_value(1_000_000).unwrap();
    assert_eq!(catalog.hint(past, Vec::new()), Err(HintQueueFull));
}

#[test]
fn the_sync_gate_lets_one_sync_per_tenant_and_a_bounded_number_at_once() {
    let catalog = PolicyCatalog::in_memory();
    let place = catalog.begin_sync(tenant()).unwrap();
    assert!(catalog.begin_sync(tenant()).is_none());
    drop(place);
    let places: Vec<SyncPlace> = (1..=MAX_SYNCS)
        .map(|value| {
            catalog
                .begin_sync(TenantId::from_value(u64::try_from(value).unwrap()).unwrap())
                .unwrap()
        })
        .collect();
    assert!(catalog.begin_sync(tenant()).is_none());
    drop(places);
    assert!(catalog.begin_sync(tenant()).is_some());
}

fn all_tenants() -> Vec<TenantId> {
    let mut tenants: Vec<TenantId> = (1..=6u64)
        .map(|value| TenantId::from_value(value).unwrap())
        .collect();
    tenants.sort();
    tenants
}

#[test]
fn the_visits_go_round_the_tenants() {
    let catalog = PolicyCatalog::in_memory();
    assert!(catalog.next_visits(TENANTS_PER_PASS).is_empty());
    for value in 1..=6u64 {
        let tenant = TenantId::from_value(value).unwrap();
        let mut sync = answer(Vec::new(), Vec::new(), true, false);
        sync.catalog.cursor.tenant_id = tenant.to_string();
        apply(&catalog, &tenant, &sync).unwrap();
    }
    let first = catalog.next_visits(TENANTS_PER_PASS);
    let second = catalog.next_visits(TENANTS_PER_PASS);
    assert_eq!(first.len(), 4);
    assert_eq!(second.len(), 4);
    assert_eq!(
        second[0],
        all_tenants()[4],
        "the next pass starts where the last ended"
    );
    let all: std::collections::BTreeSet<TenantId> =
        first.iter().chain(second.iter()).copied().collect();
    assert_eq!(all.len(), 6, "two passes visit every tenant");
}

#[test]
fn what_the_catalog_keeps_is_read_at_its_first_use_and_a_damaged_content_comes_again() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, skipped) = PolicyCatalog::open(dir.path()).unwrap();
    assert_eq!(skipped, 0);
    let egress = document("10.0.0.0/8");
    let egress_digest = digest(&egress);
    apply(
        &catalog,
        &tenant(),
        &answer(
            Vec::new(),
            vec![internal::NetworkPolicyRecord {
                metadata: metadata(
                    "egress",
                    "v1",
                    &egress_digest,
                    internal::NetworkPolicyVersionState::Active,
                    1,
                ),
                document: egress,
            }],
            true,
            false,
        ),
    )
    .unwrap();
    assert!(!catalog.is_persisted());
    assert_eq!(catalog.persist(PERSIST_PER_PASS), 2);
    assert!(catalog.is_persisted());
    let (again, skipped) = PolicyCatalog::open(dir.path()).unwrap();
    assert_eq!(skipped, 0);
    assert_eq!(again.content_count(), 0, "a start reads no content");
    assert!(again.missing_contents(&tenant(), 16).is_empty());
    let held = || again.pinned(&tenant(), &reference("egress", "v1"));
    assert!(held().is_some());
    assert_eq!(again.content_count(), 1);
    // One that is not what its name says is not held: it is asked for again, and written again.
    let file = dir.path().join("contents").join(&egress_digest[7..]);
    std::fs::write(&file, b"junk").unwrap();
    let (again, _) = PolicyCatalog::open(dir.path()).unwrap();
    assert!(again.content_of(&egress_digest).is_none());
    let missing = again.missing_contents(&tenant(), 16);
    assert_eq!(missing, [egress_digest.as_str()]);
    again
        .insert_document(&egress_digest, &document("10.0.0.0/8"))
        .unwrap();
    while again.persist(PERSIST_PER_PASS) > 0 {}
    let (again, _) = PolicyCatalog::open(dir.path()).unwrap();
    assert!(again.content_of(&egress_digest).is_some());
}

/// The binding of `cidr` alone as an inline document, the packet profile, on file at once.
fn kept_binding(catalog: &PolicyCatalog, cidr: &str) -> BoundPolicy {
    let packet = internal::NetworkInspectionProfile::Packet;
    let servers = dns(&[("192.0.2.53", None)]);
    let bound = catalog
        .bind_inline(Some(&document(cidr)), packet, Some(&servers))
        .unwrap();
    catalog.keep_now(&bound.effective.to_string());
    bound
}

fn binding_file(dir: &Path, bound: &BoundPolicy) -> PathBuf {
    let name = &bound.effective.to_string()[7..];
    dir.join("bindings").join(format!("{name}.json"))
}

#[test]
fn a_binding_is_on_file_as_soon_as_a_run_names_it() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, _) = PolicyCatalog::open(dir.path()).unwrap();
    let bound: Vec<BoundPolicy> = (0..32)
        .map(|i| kept_binding(&catalog, &format!("10.0.{i}.0/24")))
        .collect();
    // No pass ran: the process that is killed now leaves nothing behind that a start misses.
    let (again, _) = PolicyCatalog::open(dir.path()).unwrap();
    for bound in &bound {
        let held = again.binding(&bound.effective.to_string()).unwrap();
        assert_eq!(held.effective, bound.effective);
        assert_eq!(
            held.restrictions[0].digest(),
            bound.restrictions[0].digest()
        );
        assert_eq!((held.inspected, &held.dns), (false, &bound.dns));
    }
    // What is on file already is not written once more by the pass.
    assert_eq!(catalog.persist(PERSIST_PER_PASS), 0);
    assert!(catalog.is_persisted());
}

#[test]
fn a_binding_file_that_says_something_else_than_its_name_binds_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, _) = PolicyCatalog::open(dir.path()).unwrap();
    let (one, two) = (
        kept_binding(&catalog, "10.0.0.0/8"),
        kept_binding(&catalog, "192.168.0.0/16"),
    );
    let (file, other) = (
        binding_file(dir.path(), &one),
        binding_file(dir.path(), &two),
    );
    let good = std::fs::read_to_string(&file).unwrap();
    let held = |bound: &BoundPolicy| {
        let (again, _) = PolicyCatalog::open(dir.path()).unwrap();
        again.binding(&bound.effective.to_string()).is_some()
    };
    assert!(held(&one) && held(&two));
    for bad in [
        good.replace("\"inspected\":false", "\"inspected\":true"),
        good.replace("\"version\":1", "\"version\":2"),
        good.replace("192.0.2.53:53", "192.0.2.54:53"),
        good.replace("\"inspected\"", "\"later\":0,\"inspected\""),
        good[..good.len() / 2].to_owned(),
        std::fs::read_to_string(&other).unwrap(),
    ] {
        assert_ne!(bad, good);
        std::fs::write(&file, bad).unwrap();
        assert!(!held(&one));
        assert!(held(&two));
    }
    std::fs::write(&file, good).unwrap();
    assert!(held(&one));
}

#[test]
fn a_binding_whose_file_is_gone_comes_back_from_what_its_run_states() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, _) = PolicyCatalog::open(dir.path()).unwrap();
    catalog.set_deny_set([7; 32]);
    let bound = kept_binding(&catalog, "10.0.0.0/8");
    let effective = bound.effective.to_string();
    let stated = internal::NodeEffectiveNetwork {
        egress_mode: internal::EgressMode::Native,
        policy_digest: effective.clone(),
        required_capabilities: Vec::new(),
        adapter_profile_version: 1,
        inspection: internal::NetworkInspectionProfile::Packet,
        policy: internal::NetworkPolicyBinding {
            inline_digest: Some(digest(&document("10.0.0.0/8"))),
            ..Default::default()
        },
        binding_revision: 1,
        dns: Some(dns(&[("192.0.2.53", None)])),
    };
    std::fs::write(binding_file(dir.path(), &bound), b"{}").unwrap();
    let (again, _) = PolicyCatalog::open(dir.path()).unwrap();
    again.set_deny_set([7; 32]);
    assert!(again.binding(&effective).is_none());
    let other = internal::NodeEffectiveNetwork {
        dns: None,
        ..stated.clone()
    };
    assert!(
        !again.restate(&effective, &other),
        "a statement of another binding is not this one"
    );
    assert!(again.restate(&effective, &stated));
    assert_eq!(again.binding(&effective).unwrap().dns, bound.dns);
    // It is written over the damaged file.
    again.keep_now(&effective);
    let (again, _) = PolicyCatalog::open(dir.path()).unwrap();
    assert!(again.binding(&effective).is_some());
    // Under a changed deny set the file still reads, since it holds the set it was bound under.
    again.set_deny_set([8; 32]);
    assert!(again.binding(&effective).is_some());
}

#[test]
fn what_nothing_names_goes_after_its_time_and_the_rest_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, _) = PolicyCatalog::open(dir.path()).unwrap();
    let (kept, unused) = (
        kept_binding(&catalog, "10.0.0.0/8"),
        kept_binding(&catalog, "192.168.0.0/16"),
    );
    let content = |bound: &BoundPolicy| bound.restrictions[0].digest().to_string();
    let paused = document("172.16.0.0/12");
    let paused = catalog.insert(canonical(&paused).unwrap());
    let paused = paused.digest().to_string();
    let mut named = NamedPolicies::default();
    named.binding(&kept.effective.to_string());
    named.stated(&internal::NetworkPolicyBinding {
        inline_digest: Some(paused.clone()),
        ..Default::default()
    });
    while catalog.persist(PERSIST_PER_PASS) > 0 {}
    let now = Instant::now();
    assert!(!catalog.sweep_is_due(now));
    assert!(catalog.sweep_is_due(now + SWEEP_EVERY));
    assert_eq!(catalog.sweep(&named, now + UNUSED_FOR / 2), 0);
    let later = now + UNUSED_FOR + Duration::from_secs(1);
    let (gone, stays) = (content(&unused), content(&kept));
    drop(unused);
    assert_eq!(catalog.sweep(&named, later), 2, "a binding and its content");
    // On file and in memory alike, and in a catalog that is opened after it.
    let (again, _) = PolicyCatalog::open(dir.path()).unwrap();
    for catalog in [&catalog, &again] {
        assert!(catalog.content_of(&gone).is_none());
        assert!(catalog.content_of(&stays).is_some());
        assert!(catalog.content_of(&paused).is_some());
        assert!(catalog.binding(&kept.effective.to_string()).is_some());
    }
    // What was never asked for since the start goes too; the rest is on file alone.
    let (again, _) = PolicyCatalog::open(dir.path()).unwrap();
    let nothing = NamedPolicies::default();
    assert_eq!(again.sweep(&nothing, now + UNUSED_FOR / 2), 0);
    assert_eq!(again.sweep(&nothing, later + UNUSED_FOR), 3);
    let left = |sub: &str| std::fs::read_dir(dir.path().join(sub)).unwrap().count();
    assert_eq!((left("contents"), left("bindings")), (0, 0));
}

#[test]
fn a_burst_of_starts_under_one_document_compiles_it_once() {
    let catalog = PolicyCatalog::in_memory();
    let inline = document("10.0.0.0/8");
    let binding = internal::NetworkPolicyBinding {
        inline_digest: Some(digest(&inline)),
        ..Default::default()
    };
    let packet = internal::NetworkInspectionProfile::Packet;
    let bind = |document| catalog.bind(&tenant(), &binding, Some(document), packet, None);
    let first = bind(&inline).unwrap();
    // The digest names the content the node holds: the document beside it is not read again.
    let again = bind(&document("192.168.0.0/16")).unwrap();
    assert!(Arc::ptr_eq(&first.restrictions[0], &again.restrictions[0]));
}

/// A catalog that knows `egress@v1` (pinned to `egress`'s content) and `grant@v1`.
fn catalog_with(
    egress: &internal::NetworkPolicyDocument,
    grant: &internal::NetworkPolicyDocument,
) -> PolicyCatalog {
    let catalog = PolicyCatalog::in_memory();
    let record = |policy: &str, document: &internal::NetworkPolicyDocument, revision| {
        internal::NetworkPolicyRecord {
            metadata: metadata(
                policy,
                "v1",
                &digest(document),
                internal::NetworkPolicyVersionState::Active,
                revision,
            ),
            document: document.clone(),
        }
    };
    apply(
        &catalog,
        &tenant(),
        &answer(
            Vec::new(),
            vec![record("egress", egress, 1), record("grant", grant, 2)],
            true,
            false,
        ),
    )
    .unwrap();
    catalog
}

fn pin(policy: &str, document: &internal::NetworkPolicyDocument) -> internal::NetworkPolicyPin {
    internal::NetworkPolicyPin {
        reference: reference(policy, "v1"),
        content_digest: digest(document),
    }
}

fn dns(servers: &[(&str, Option<u32>)]) -> internal::NetworkDns {
    internal::NetworkDns {
        servers: servers
            .iter()
            .map(|(address, port)| internal::NetworkDnsServer {
                address: (*address).to_owned(),
                port: *port,
            })
            .collect(),
    }
}

#[test]
fn a_binding_is_named_by_its_effective_digest_and_resolves_to_its_composition() {
    let egress = document("10.0.0.0/8");
    let grant = document("192.168.0.0/16");
    let catalog = catalog_with(&egress, &grant);
    let binding = internal::NetworkPolicyBinding {
        mandatory_epoch: 3,
        ceiling: None,
        restrictions: vec![pin("egress", &egress)],
        grants: Some(vec![pin("grant", &grant)]),
        inline_digest: None,
    };
    let inspected = catalog
        .bind(
            &tenant(),
            &binding,
            None,
            internal::NetworkInspectionProfile::HttpTlsSni,
            None,
        )
        .unwrap();
    assert!(inspected.inspected);
    assert_eq!(inspected.restrictions.len(), 1);
    assert_eq!(inspected.grants.as_ref().map(Vec::len), Some(1));
    // The profile and the DNS servers are part of the name: each pair is a binding of its own.
    let packet = catalog
        .bind(
            &tenant(),
            &binding,
            None,
            internal::NetworkInspectionProfile::Packet,
            None,
        )
        .unwrap();
    assert_ne!(packet.effective, inspected.effective);
    let resolver = catalog
        .bind(
            &tenant(),
            &binding,
            None,
            internal::NetworkInspectionProfile::HttpTlsSni,
            Some(&dns(&[("192.0.2.53", None), ("2001:db8::53", Some(5353))])),
        )
        .unwrap();
    assert_ne!(resolver.effective, inspected.effective);
    assert_eq!(
        resolver.dns[0].port(),
        53,
        "a server that names no port is asked on 53"
    );
    assert_eq!(resolver.dns[1].port(), 5353);
    assert_eq!(catalog.binding_count(), 3);
    // The same network binds to the same name again.
    let again = catalog
        .bind(
            &tenant(),
            &binding,
            None,
            internal::NetworkInspectionProfile::HttpTlsSni,
            None,
        )
        .unwrap();
    assert_eq!(again.effective, inspected.effective);
    assert_eq!(catalog.binding_count(), 3);
    // An admission's digest resolves to the composition.
    let resolved = catalog.binding(&inspected.effective.to_string()).unwrap();
    assert_eq!(resolved.effective, inspected.effective);
    assert_eq!(
        resolved.restrictions[0].digest().to_string(),
        digest(&egress)
    );
    assert!(resolved.inspected);
    assert!(
        catalog
            .binding(&format!("sha256:{}", "0".repeat(64)))
            .is_none()
    );
    assert!(catalog.binding("not a digest").is_none());
    // A change of the node's deny set names every binding anew.
    catalog.set_deny_set([7; 32]);
    let denied = catalog
        .bind(
            &tenant(),
            &binding,
            None,
            internal::NetworkInspectionProfile::HttpTlsSni,
            None,
        )
        .unwrap();
    assert_ne!(denied.effective, inspected.effective);
}

#[test]
fn a_binding_of_an_epoch_the_tenant_has_left_is_refused() {
    let egress = document("10.0.0.0/8");
    let catalog = catalog_with(&egress, &document("192.168.0.0/16"));
    let bind = |tenant: &TenantId, epoch: u64| {
        let binding = internal::NetworkPolicyBinding {
            mandatory_epoch: epoch,
            ..Default::default()
        };
        let profile = internal::NetworkInspectionProfile::HttpTlsSni;
        catalog.bind(tenant, &binding, None, profile, None)
    };
    let refused = bind(&tenant(), 2).unwrap_err();
    assert_eq!(
        refused.status_code(),
        StatusCode::Internal(InternalCode::NetworkUnavailable)
    );
    assert!(bind(&tenant(), 3).is_ok());
    // The cell may know a newer epoch before the node does.
    assert!(bind(&tenant(), 4).is_ok());
    // A tenant the node has not synchronized has no epoch to compare with.
    assert!(bind(&TenantId::parse("t0a1b2c4").unwrap(), 1).is_ok());
}

#[test]
fn a_binding_the_tenant_s_scope_does_not_back_is_refused() {
    let egress = document("10.0.0.0/8");
    let grant = document("192.168.0.0/16");
    let catalog = catalog_with(&egress, &grant);
    let bind = |binding: &internal::NetworkPolicyBinding,
                inline: Option<&internal::NetworkPolicyDocument>| {
        catalog.bind(
            &tenant(),
            binding,
            inline,
            internal::NetworkInspectionProfile::HttpTlsSni,
            None,
        )
    };
    let unknown = internal::NetworkPolicyBinding {
        restrictions: vec![internal::NetworkPolicyPin {
            reference: reference("absent", "v1"),
            content_digest: digest(&egress),
        }],
        mandatory_epoch: 3,
        ..Default::default()
    };
    let refused = bind(&unknown, None).unwrap_err();
    assert_eq!(
        refused.status_code(),
        StatusCode::Internal(InternalCode::NetworkUnavailable)
    );
    // A pin whose content is not the version's.
    let other = internal::NetworkPolicyBinding {
        restrictions: vec![internal::NetworkPolicyPin {
            reference: reference("egress", "v1"),
            content_digest: digest(&grant),
        }],
        mandatory_epoch: 3,
        ..Default::default()
    };
    assert!(bind(&other, None).is_err());
    // Inline content must be the content the binding names.
    let inline = document("172.16.0.0/12");
    let named = internal::NetworkPolicyBinding {
        inline_digest: Some(digest(&document("172.17.0.0/16"))),
        mandatory_epoch: 3,
        ..Default::default()
    };
    assert_eq!(
        bind(&named, Some(&inline)).unwrap_err().status_code(),
        StatusCode::Internal(InternalCode::InvalidRequest)
    );
    let matching = internal::NetworkPolicyBinding {
        inline_digest: Some(digest(&inline)),
        mandatory_epoch: 3,
        ..Default::default()
    };
    let bound = bind(&matching, Some(&inline)).unwrap();
    assert_eq!(bound.restrictions.len(), 1, "inline content intersects");
    // A domain rule cannot be enforced by packet rules.
    let domains: internal::NetworkPolicyDocument = serde_json::from_value(json!({
        "allow": {"mode": "rules", "rules": [{"transport": "tcp", "domains": ["example.com"]}]},
        "deny": []
    }))
    .unwrap();
    let packet = catalog
        .bind_inline(
            Some(&domains),
            internal::NetworkInspectionProfile::Packet,
            None,
        )
        .unwrap_err();
    assert_eq!(
        packet.status_code(),
        StatusCode::Internal(InternalCode::InvalidRequest)
    );
    assert!(
        catalog
            .bind_inline(
                Some(&domains),
                internal::NetworkInspectionProfile::HttpTlsSni,
                None
            )
            .is_ok()
    );
    // A revoked tenant binds nothing.
    let mut revoked = answer(Vec::new(), Vec::new(), false, false);
    revoked.revoked = true;
    apply(&catalog, &tenant(), &revoked).unwrap();
    assert!(bind(&matching, Some(&inline)).is_err());
}

#[test]
fn an_empty_selection_binds_the_deny_set_alone_and_bindings_are_kept_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, _) = PolicyCatalog::open(dir.path()).unwrap();
    let open = catalog
        .bind_inline(None, internal::NetworkInspectionProfile::HttpTlsSni, None)
        .unwrap();
    assert!(open.restrictions.is_empty() && open.grants.is_none());
    let inline = document("10.0.0.0/8");
    let fenced = catalog
        .bind_inline(
            Some(&inline),
            internal::NetworkInspectionProfile::Packet,
            Some(&dns(&[("192.0.2.53", None)])),
        )
        .unwrap();
    assert!(!catalog.is_persisted());
    while catalog.persist(PERSIST_PER_PASS) > 0 {}
    assert!(catalog.is_persisted());
    let (again, skipped) = PolicyCatalog::open(dir.path()).unwrap();
    assert_eq!(skipped, 0);
    let kept = again.binding(&fenced.effective.to_string()).unwrap();
    assert_eq!(kept.restrictions[0].digest().to_string(), digest(&inline));
    assert!(!kept.inspected);
    assert_eq!(kept.dns, fenced.dns);
    assert!(again.binding(&open.effective.to_string()).is_some());
    // Bad DNS servers are refused.
    assert!(
        catalog
            .bind_inline(
                None,
                internal::NetworkInspectionProfile::HttpTlsSni,
                Some(&dns(&[("not an address", None)])),
            )
            .is_err()
    );
    assert!(
        catalog
            .bind_inline(
                None,
                internal::NetworkInspectionProfile::HttpTlsSni,
                Some(&dns(&[("192.0.2.53", Some(70_000))])),
            )
            .is_err()
    );
}

#[test]
fn a_binding_names_the_pins_its_tenant_s_scope_misses() {
    let egress = document("10.0.0.0/8");
    let grant = document("192.168.0.0/16");
    let catalog = catalog_with(&egress, &grant);
    let binding = internal::NetworkPolicyBinding {
        mandatory_epoch: 0,
        ceiling: Some(pin("absent-ceiling", &egress)),
        restrictions: vec![pin("egress", &egress), pin("absent", &egress)],
        grants: Some(vec![pin("grant", &grant)]),
        inline_digest: None,
    };
    let missing = catalog.missing_pins(&tenant(), &binding);
    assert_eq!(
        missing,
        vec![reference("absent", "v1"), reference("absent-ceiling", "v1")]
    );
    let held = internal::NetworkPolicyBinding {
        ceiling: None,
        restrictions: vec![pin("egress", &egress)],
        ..binding
    };
    assert!(catalog.missing_pins(&tenant(), &held).is_empty());
}

#[tokio::test]
async fn a_start_waits_in_the_gate_for_its_tenant_s_sync_and_past_its_deadline_is_refused() {
    let catalog = PolicyCatalog::in_memory();
    let running = catalog.begin_sync(tenant()).unwrap();
    let waiter = {
        let catalog = catalog.clone();
        tokio::spawn(async move {
            catalog
                .wait_sync(
                    tenant(),
                    tokio::time::Instant::now() + std::time::Duration::from_secs(5),
                )
                .await
                .map(drop)
        })
    };
    tokio::task::yield_now().await;
    assert_eq!(catalog.sync_waiters(), 1);
    drop(running);
    waiter.await.unwrap().unwrap();
    assert_eq!(catalog.sync_waiters(), 0);

    let held = catalog.begin_sync(tenant()).unwrap();
    let late = catalog
        .wait_sync(
            tenant(),
            tokio::time::Instant::now() + std::time::Duration::from_millis(100),
        )
        .await;
    assert!(late.is_err(), "a waiter whose deadline passes is refused");
    assert_eq!(catalog.sync_waiters(), 0);
    drop(held);
}

#[tokio::test]
async fn the_gate_refuses_a_waiter_past_its_bound() {
    let catalog = PolicyCatalog::in_memory();
    let _held = catalog.begin_sync(tenant()).unwrap();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
    let mut waiters = Vec::new();
    for _ in 0..MAX_WAITERS {
        let catalog = catalog.clone();
        waiters.push(tokio::spawn(async move {
            catalog.wait_sync(tenant(), deadline).await.map(drop)
        }));
    }
    while catalog.sync_waiters() < MAX_WAITERS {
        tokio::task::yield_now().await;
    }
    let refused = catalog.wait_sync(tenant(), deadline).await;
    assert!(
        refused
            .err()
            .is_some_and(|error| error.to_string().contains("waiter limit reached"))
    );
    for waiter in waiters {
        waiter.abort();
    }
}

#[test]
fn a_live_update_keeps_the_dns_servers_of_the_binding_it_replaces() {
    let catalog = PolicyCatalog::in_memory();
    let servers = dns(&[("192.0.2.53", None)]);
    let current = catalog
        .bind_inline(
            Some(&document("10.0.0.0/8")),
            internal::NetworkInspectionProfile::Packet,
            Some(&servers),
        )
        .unwrap();
    let kept = catalog
        .bind_inline(
            Some(&document("192.168.0.0/16")),
            internal::NetworkInspectionProfile::Packet,
            Some(&servers),
        )
        .unwrap();
    catalog
        .check_update(&current.effective.to_string(), &kept)
        .unwrap();
    let changed = catalog
        .bind_inline(
            Some(&document("192.168.0.0/16")),
            internal::NetworkInspectionProfile::Packet,
            Some(&dns(&[("198.51.100.53", None)])),
        )
        .unwrap();
    let refused = catalog
        .check_update(&current.effective.to_string(), &changed)
        .unwrap_err();
    assert_eq!(
        refused.status_code(),
        StatusCode::Internal(InternalCode::InvalidRequest)
    );
    // A binding the node does not hold proves nothing of its servers.
    let unknown = format!("sha256:{}", "e".repeat(64));
    assert_eq!(
        catalog
            .check_update(&unknown, &kept)
            .unwrap_err()
            .status_code(),
        StatusCode::Internal(InternalCode::NetworkUnavailable)
    );
}

#[test]
fn a_dns_server_the_node_refuses_refuses_the_binding_before_anything_is_kept() {
    let catalog = PolicyCatalog::in_memory();
    catalog.set_server_check(ServerCheck(Arc::new(
        |servers: &[SocketAddr]| match servers.iter().find(|server| server.ip().is_loopback()) {
            Some(server) => Err(format!("{server}: an address of the node")),
            None => Ok(()),
        },
    )));
    let refused = catalog
        .bind_inline(
            None,
            internal::NetworkInspectionProfile::Packet,
            Some(&dns(&[("192.0.2.53", None), ("127.0.0.1", Some(5353))])),
        )
        .unwrap_err();
    assert_eq!(
        refused.status_code(),
        StatusCode::Internal(InternalCode::Unsupported)
    );
    assert_eq!(catalog.binding_count(), 0);
    assert!(
        catalog
            .bind_inline(
                None,
                internal::NetworkInspectionProfile::Packet,
                Some(&dns(&[("192.0.2.53", None)])),
            )
            .is_ok()
    );
    assert_eq!(catalog.binding_count(), 1);
}

#[test]
fn a_policy_that_audits_needs_the_node_s_file() {
    let catalog = PolicyCatalog::in_memory();
    let mut audited = document("10.0.0.0/8");
    audited.audit = Some(internal::NetworkPolicyAudit::Metadata);
    let bind = |document: &internal::NetworkPolicyDocument| {
        let profile = internal::NetworkInspectionProfile::HttpTlsSni;
        catalog.bind_inline(Some(document), profile, None)
    };
    let kept = bind(&audited).unwrap();
    catalog.set_audits(false);
    assert_eq!(
        bind(&audited).unwrap_err().status_code(),
        StatusCode::Internal(InternalCode::Unsupported)
    );
    assert!(bind(&document("10.0.0.0/8")).is_ok());
    // What was bound before the setting went goes on.
    assert!(catalog.binding(&kept.effective.to_string()).is_some());
}

// ---- what a catalog that begins again, a late page and a wrong one may change

use internal::NetworkPolicyVersionState::{Active, Retired, Revoked};

/// A page of the catalog `epoch` in changes `(version, state, revision)`: its cursor stands at
/// `after` of `watermark`, and it is the last where the two agree.
fn page(
    epoch: u128,
    (after, watermark): (u64, u64),
    changes: &[(&str, internal::NetworkPolicyVersionState, u64)],
) -> internal::NodeNetworkPolicySyncResponse {
    let epoch = Uuid::from_bytes(epoch.to_be_bytes());
    let content = digest(&document("10.0.0.0/8"));
    let of = |&(version, state, revision): &(&str, _, u64)| internal::NetworkPolicyMetadata {
        catalog_epoch: epoch,
        ..metadata("egress", version, &content, state, revision)
    };
    let has_more = after < watermark;
    let mut answer = answer(
        changes.iter().map(of).collect(),
        Vec::new(),
        false,
        has_more,
    );
    answer.catalog.cursor = internal::NetworkPolicyCursor {
        tenant_id: tenant().to_string(),
        epoch,
        mode: if has_more {
            internal::NetworkPolicySyncMode::Baseline
        } else {
            internal::NetworkPolicySyncMode::Changes
        },
        after,
        watermark,
    };
    answer
}

fn reset(
    mut answer: internal::NodeNetworkPolicySyncResponse,
) -> internal::NodeNetworkPolicySyncResponse {
    answer.catalog.reset = true;
    answer
}

fn state(catalog: &PolicyCatalog, version: &str) -> Option<internal::NetworkPolicyVersionState> {
    Some(catalog.version(&tenant(), "egress", version)?.state)
}

#[test]
fn a_catalog_that_begins_again_undoes_no_revocation() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, _) = PolicyCatalog::open(dir.path()).unwrap();
    let whole = [
        ("v1", Revoked, 50),
        ("v2", Active, 40),
        ("v3", Active, 41),
        ("v4", Retired, 42),
    ];
    apply(&catalog, &tenant(), &reset(page(1, (50, 50), &whole))).unwrap();
    // The control store was restored to where v1 was active, and v3 and v4 were not made yet.
    let first = reset(page(2, (1, 2), &[("v1", Active, 1)]));
    assert!(apply(&catalog, &tenant(), &first).unwrap().has_more);
    assert_eq!(state(&catalog, "v1"), Some(Revoked));
    // Until the baseline ends, what the node held binds as before.
    assert_eq!(state(&catalog, "v2"), Some(Active));
    assert_eq!(state(&catalog, "v3"), Some(Active));
    // A restart in the middle forgets none of it.
    while catalog.persist(PERSIST_PER_PASS) > 0 {}
    let (catalog, skipped) = PolicyCatalog::open(dir.path()).unwrap();
    assert_eq!(skipped, 0);
    apply(&catalog, &tenant(), &page(2, (2, 2), &[("v2", Revoked, 2)])).unwrap();
    let states = ["v1", "v2", "v3", "v4"].map(|version| state(&catalog, version));
    assert_eq!(states, [Some(Revoked), Some(Revoked), None, Some(Retired)]);
}

#[test]
fn a_page_that_comes_again_moves_nothing_back() {
    let catalog = PolicyCatalog::in_memory();
    let asked = catalog.sync_request(&tenant(), &[]);
    let one = reset(page(1, (1, 2), &[("v1", Active, 1)]));
    catalog.apply_sync(&tenant(), &asked, &one).unwrap();
    apply(&catalog, &tenant(), &page(1, (2, 2), &[("v2", Active, 2)])).unwrap();
    apply(&catalog, &tenant(), &page(1, (3, 3), &[("v1", Revoked, 3)])).unwrap();
    let before = catalog.sync_request(&tenant(), &[]);
    catalog.apply_sync(&tenant(), &asked, &one).unwrap();
    assert_eq!(catalog.sync_request(&tenant(), &[]), before);
    assert_eq!(state(&catalog, "v1"), Some(Revoked));
    // A late page may still say that something ended, and one of another catalog says nothing.
    let mut late = reset(page(1, (3, 3), &[("v2", Retired, 3)]));
    late.revoked = true;
    catalog.apply_sync(&tenant(), &asked, &late).unwrap();
    assert_eq!(state(&catalog, "v2"), Some(Retired));
    assert!(catalog.scope(&tenant()).unwrap().revoked);
    let other = reset(page(2, (9, 9), &[("v2", Revoked, 9)]));
    assert!(catalog.apply_sync(&tenant(), &asked, &other).is_err());
    assert_eq!(state(&catalog, "v2"), Some(Retired));
}

#[test]
fn a_page_that_contradicts_itself_or_what_is_held_changes_nothing() {
    let catalog = PolicyCatalog::in_memory();
    let held = [("v1", Active, 1), ("v2", Active, 2)];
    apply(&catalog, &tenant(), &reset(page(1, (2, 2), &held))).unwrap();
    let before = catalog.sync_request(&tenant(), &[]);
    let good = page(1, (3, 3), &[("v2", Revoked, 3)]);
    let broken = |change: fn(&mut internal::NodeNetworkPolicySyncResponse)| {
        let mut page = good.clone();
        change(&mut page);
        page
    };
    let other = digest(&document("192.168.0.0/16"));
    let mut content = good.clone();
    content.catalog.changes[0].content_digest = other;
    for (what, page) in [
        (
            "one revision, two states",
            page(1, (3, 3), &[("v1", Revoked, 3), ("v1", Active, 3)]),
        ),
        ("another content", content),
        (
            "a position behind the call",
            page(1, (1, 1), &[("v1", Active, 1)]),
        ),
        ("another epoch without a reset", page(2, (9, 9), &[])),
        (
            "more to come at the end",
            broken(|p| p.catalog.has_more = true),
        ),
        (
            "no more in a baseline",
            broken(|p| {
                p.catalog.cursor.mode = internal::NetworkPolicySyncMode::Baseline;
            }),
        ),
        (
            "a version of another catalog",
            broken(|p| {
                p.catalog.changes[0].catalog_epoch = Uuid::from_bytes([9; 16]);
            }),
        ),
        (
            "a version of another tenant beside a good one",
            broken(|p| {
                let mut other = p.catalog.changes[0].clone();
                "t9z8y7x6".clone_into(&mut other.tenant_id);
                other.reference.version = "v7".to_owned();
                p.catalog.changes.push(other);
            }),
        ),
        (
            "more changes than asked for",
            broken(|p| {
                p.catalog.changes = vec![p.catalog.changes[0].clone(); 129];
            }),
        ),
    ] {
        assert!(apply(&catalog, &tenant(), &page).is_err(), "{what}");
        assert_eq!(catalog.sync_request(&tenant(), &[]), before, "{what}");
        assert_eq!(state(&catalog, "v1"), Some(Active), "{what}");
        assert_eq!(state(&catalog, "v2"), Some(Active), "{what}");
    }
    // A required version that nobody asked for.
    let mut unasked = good.clone();
    unasked
        .catalog
        .required
        .push(internal::NetworkPolicyRecord {
            metadata: unasked.catalog.changes[0].clone(),
            document: document("10.0.0.0/8"),
        });
    let asked = catalog.sync_request(&tenant(), &[]);
    assert!(catalog.apply_sync(&tenant(), &asked, &unasked).is_err());
    apply(&catalog, &tenant(), &good).unwrap();
    assert_eq!(state(&catalog, "v2"), Some(Revoked));
}

#[test]
fn a_version_made_again_after_a_restore_is_the_new_one() {
    let catalog = PolicyCatalog::in_memory();
    apply(
        &catalog,
        &tenant(),
        &reset(page(1, (5, 5), &[("v5", Active, 5)])),
    )
    .unwrap();
    let mut again = reset(page(2, (3, 3), &[("v5", Active, 3)]));
    let content = digest(&document("192.168.0.0/16"));
    again.catalog.changes[0].content_digest.clone_from(&content);
    apply(&catalog, &tenant(), &again).unwrap();
    let held = catalog.version(&tenant(), "egress", "v5").unwrap();
    assert_eq!((held.content_digest, held.revision), (content, 3));
}

#[test]
fn pages_in_any_order_never_lower_a_state() {
    // A small generator, so that a failure repeats.
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % below
    };
    let versions = ["v1", "v2", "v3", "v4"];
    for _ in 0..200 {
        let catalog = PolicyCatalog::in_memory();
        let mut asked = Vec::new();
        let mut highest = [0u8; 4];
        for _ in 0..40 {
            asked.push(catalog.sync_request(&tenant(), &[]));
            let request = asked[usize::try_from(next(asked.len() as u64)).unwrap()].clone();
            let n = usize::try_from(next(4)).unwrap();
            let state = [Active, Retired, Revoked][usize::try_from(next(3)).unwrap()];
            let at = 1 + next(20);
            let mut answer = page(
                1 + u128::from(next(2)),
                (at, at + next(2)),
                &[(versions[n], state, at)],
            );
            answer.catalog.reset = next(2) == 0;
            let taken = catalog.apply_sync(&tenant(), &request, &answer).is_ok();
            if taken {
                highest[n] = highest[n].max(state_of(state));
            }
            for (version, highest) in versions.iter().zip(highest) {
                let held = catalog.version(&tenant(), "egress", version);
                let held = held.map(|view| state_of(view.state));
                // Only an active version may go.
                assert!(held == Some(highest) || (held.is_none() && highest == 0));
            }
        }
    }
}

/// A binding of the pins `(policy, version, digest)`: a restriction, a grant and a ceiling.
fn pinning(pins: [Option<(&str, &str, &str)>; 3]) -> internal::NetworkPolicyBinding {
    let pin = |(policy, version, digest): (&str, &str, &str)| internal::NetworkPolicyPin {
        reference: reference(policy, version),
        content_digest: digest.to_owned(),
    };
    let [restriction, grant, ceiling] = pins;
    internal::NetworkPolicyBinding {
        mandatory_epoch: 3,
        ceiling: ceiling.map(pin),
        restrictions: restriction.map(pin).into_iter().collect(),
        grants: grant.map(|grant| vec![pin(grant)]),
        inline_digest: None,
    }
}

#[test]
fn a_revocation_names_what_it_ends_and_its_tenant_is_told_once() {
    use internal::NetworkPolicyVersionState::{Active, Retired, Revoked};
    let catalog = PolicyCatalog::in_memory();
    let (one, two) = (
        digest(&document("10.0.0.0/8")),
        digest(&document("10.1.0.0/16")),
    );
    let says = |state, revision| {
        let versions = vec![
            metadata("web", "v1", &one, state, revision),
            metadata("web", "v2", &two, Active, 1),
        ];
        answer(versions, Vec::new(), revision == 1, false)
    };
    let mut first = says(Active, 1);
    first.mandatory_epoch = 0;
    apply(&catalog, &tenant(), &first).unwrap();
    assert!(catalog.take_narrowed().is_empty(), "nothing shrank");
    let v1 = Some(("web", "v1", one.as_str()));
    let v2 = Some(("web", "v2", two.as_str()));
    let named = [
        pinning([v1, None, None]),
        pinning([v2, v1, None]),
        pinning([v2, None, v1]),
    ];
    apply(&catalog, &tenant(), &says(Retired, 2)).unwrap();
    // The epoch rose from 0 to 3. A retired version keeps what stands.
    assert_eq!(catalog.take_narrowed(), BTreeSet::from([tenant()]));
    for binding in &named {
        assert_eq!(catalog.revocation(&tenant(), binding), None);
    }
    for revision in [3, 4] {
        apply(&catalog, &tenant(), &says(Revoked, revision)).unwrap();
        let told = usize::from(revision == 3);
        assert_eq!(catalog.take_narrowed().len(), told, "it is news once");
    }
    let revoked = Some(Revocation::Version("web@v1".to_owned()));
    for binding in &named {
        assert_eq!(catalog.revocation(&tenant(), binding), revoked);
    }
    assert_eq!(
        catalog.revocation(&tenant(), &pinning([v2, None, None])),
        None
    );
    // Another content under the name is another version, which nobody revoked.
    let other = Some(("web", "v1", two.as_str()));
    assert_eq!(
        catalog.revocation(&tenant(), &pinning([other, None, None])),
        None
    );

    let mut gone = says(Revoked, 5);
    gone.revoked = true;
    apply(&catalog, &tenant(), &gone).unwrap();
    assert_eq!(catalog.take_narrowed().len(), 1);
    let binding = pinning([v2, None, None]);
    assert_eq!(
        catalog.revocation(&tenant(), &binding),
        Some(Revocation::Tenant)
    );
    // A tenant can get its authority back; a version cannot.
    apply(&catalog, &tenant(), &says(Active, 6)).unwrap();
    assert_eq!(catalog.revocation(&tenant(), &binding), None);
    assert_eq!(catalog.revocation(&tenant(), &named[0]), revoked);
}

#[test]
fn a_version_the_cell_says_is_revoked_without_its_content_is_remembered() {
    let dir = tempfile::tempdir().unwrap();
    let (catalog, _) = PolicyCatalog::open(dir.path()).unwrap();
    let named = digest(&document("10.0.0.0/8"));
    let binding = pinning([Some(("web", "v1", &named)), None, None]);
    let other = pinning([Some(("web", "v2", &named)), None, None]);
    let mut says = answer(Vec::new(), Vec::new(), true, false);
    says.mandatory_epoch = 0;
    says.catalog.missing = [
        ("v1", internal::NetworkPolicyMissingReason::Revoked),
        ("v2", internal::NetworkPolicyMissingReason::Unknown),
    ]
    .into_iter()
    .map(|(version, reason)| internal::NetworkPolicyMissing {
        reference: reference("web", version),
        reason,
    })
    .collect();
    apply(&catalog, &tenant(), &says).unwrap();
    assert_eq!(catalog.take_narrowed().len(), 1);
    while catalog.persist(PERSIST_PER_PASS) > 0 {}
    let (again, _) = PolicyCatalog::open(dir.path()).unwrap();
    for catalog in [catalog, again] {
        let revoked = Some(Revocation::Version("web@v1".to_owned()));
        assert_eq!(catalog.revocation(&tenant(), &binding), revoked);
        assert_eq!(catalog.revocation(&tenant(), &other), None);
    }
}

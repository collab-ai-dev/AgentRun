//! Builders of the models the unit tests exchange.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_placement::nodes::NodeList;
use agentrun_domain::ReturnMargin;
use agentrun_internal_api::models as internal;
use agentrun_scheduling::{
    DISK, Holding, HoldingFlags, MEMORY, MIB, NATIVE_NETWORK_SLOTS, NodeKey, NodeSnapshot,
    NodeTraits, ResourceVector, RestoreFormat, SANDBOX, VCPU,
};

use crate::config::ClassLimits;
use crate::create::{CreateSettings, default_network};

/// The tenant of the unit tests.
pub(crate) const TENANT: &str = "tenant01";

/// A read of the node registry sent `ms` milliseconds into the test, at that time of the epoch.
pub(crate) fn read_at(ms: u64) -> crate::registry::ReadStart {
    crate::registry::ReadStart {
        monotonic_ns: Some(ms * 1_000_000),
        unix_ms: ms,
    }
}

/// A tenant policy.
pub(crate) fn policy(tenant: &str, epoch: u64, revoked: bool) -> internal::TenantPolicy {
    internal::TenantPolicy {
        tenant_id: tenant.to_owned(),
        auth_epoch: epoch,
        network_ceiling: None,
        revoked,
        quota_mode: internal::QuotaMode::Off,
        quota_limit: 0,
        quota_margin: 0,
        redis_degrade: internal::RedisDegradeMode::LocalRateLimit,
        local_bucket_capacity: 10,
        local_refill_per_second: 1.0,
        archive_target: internal::ArchiveTarget::ObjectStorage,
        archive_after_secs: 0,
        artifact_sharing: internal::ArtifactSharing::Grants,
        fork_max: 100,
        sandbox_vcpus_max: 32,
        sandbox_mem_mib_max: 65_536,
        default_class: internal::SandboxClass::LatencySensitive,
        max_class: internal::SandboxClass::LatencySensitive,
        remote_memory: vec![internal::RemoteMemoryBackend::Device],
        rootfs: vec![internal::RootfsRealization::Served],
        virt: internal::TenantVirt::Any,
        replica_period_secs: None,
        data_disk_gib_max: None,
        disk_version_keep_last_count: None,
        durable_disk_version_gib_max: None,
        durable_disk_version_max: None,
        config_revision: None,
        updated_at: 0,
    }
}

/// A policy snapshot.
pub(crate) fn snapshot(
    revision: u64,
    policies: Vec<internal::TenantPolicy>,
) -> internal::TenantPolicySnapshot {
    internal::TenantPolicySnapshot {
        epoch: "e".to_owned(),
        revision,
        template_generation: 0,
        policies,
        warm_profiles: Vec::new(),
        warm_templates: Vec::new(),
    }
}

/// A node's record of a running sandbox owned by `node` at `instance`.
pub(crate) fn record(
    sandbox: &str,
    node: &str,
    instance: agentrun_identity::Uuid,
) -> internal::NodeSandboxRecord {
    internal::NodeSandboxRecord {
        sandbox_id: sandbox.to_owned(),
        execution_id: Some(agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(7))),
        tenant_id: TENANT.to_owned(),
        template_ref: "base".to_owned(),
        tools_image: None,
        envd: None,
        backend: internal::NodeBackend::Simulated,
        cpu_template: "t2".to_owned(),
        state: internal::NodeSandboxLifecycle::Running,
        tenancy: "0".to_owned(),
        owner: internal::NodeInstanceKey {
            node_id: node.to_owned(),
            instance_uid: instance,
        },
        seq: "1".to_owned(),
        resources: internal::ResourceRequest {
            vcpus: 2,
            mem_mib: 2_048,
            disk_mib: 4_096,
            scratch_mib: None,
        },
        vcpus_max: None,
        mem_resize: None,
        class: internal::SandboxClass::LatencySensitive,
        limits: internal::SandboxLimits::default(),
        diagnostics: None,
        memory_guard: None,
        idle_reclaim: None,
        labels: HashMap::new(),
        effective_lifecycle: internal::LifecyclePolicy {
            ttl_secs: Some(3_600),
            on_expiry: Some(internal::ExpiryAction::Kill),
            auto_resume: Some(true),
            expiry_pause_kind: None,
            idle_timeout_secs: None,
        },
        effective_network: internal::NodeEffectiveNetwork {
            egress_mode: internal::EgressMode::Native,
            policy_digest: format!("sha256:{}", "0".repeat(64)),
            required_capabilities: Vec::new(),
            adapter_profile_version: 1,
            inspection: internal::NetworkInspectionProfile::HttpTlsSni,
            policy: internal::NetworkPolicyBinding {
                mandatory_epoch: 0,
                ceiling: None,
                restrictions: Vec::new(),
                grants: None,
                inline_digest: None,
            },
            binding_revision: 1,
            dns: None,
        },
        pause_kind: None,
        resume_mode: None,
        checkpoint_artifact_id: None,
        memory_base: None,
        application_start: None,
        warm_key: None,
        end_reason: None,
        ended_here: None,
        archive_in_flight: None,
        mounts: None,
        live_fs: None,
        kept_versions: None,
        toolkit_mounts: None,
        export_path: None,
        exports: None,
        replica_period_secs: None,
        replicated_at: None,
        created_at: 1_000,
        updated_at: 2_000,
        expires_at: 3_000,
    }
}

/// The sandboxes nobody accepted, each to be killed at its node.
#[derive(Debug, Default)]
pub(crate) struct Killed(
    parking_lot::Mutex<Vec<(agentrun_identity::OperationId, agentrun_identity::SandboxId)>>,
);

impl Killed {
    /// The sandboxes, in the order they were left.
    pub(crate) fn sandboxes(&self) -> Vec<agentrun_identity::SandboxId> {
        self.0.lock().iter().map(|(_, sandbox)| *sandbox).collect()
    }
}

impl agentrun_cp_placement::worker::Strays for Killed {
    fn stray(
        &self,
        _node: &agentrun_scheduling::NodeKey,
        operation: agentrun_identity::OperationId,
        sandbox: agentrun_identity::SandboxId,
    ) {
        self.0.lock().push((operation, sandbox));
    }
}

/// A call's origin, method and path.
type CallKey = (String, String, String);

/// A call made: its origin, method, path and body.
type Call = (String, String, String, Option<Vec<u8>>);

/// A scripted answer: its status, body and headers.
/// What a node of the channel `pulse` reports of its idle stock: key, ready, being built.
pub(crate) fn stock_of(
    pulse: &agentrun_cp_placement::view::Pulse,
    stock: impl IntoIterator<Item = (agentrun_scheduling::StockKey, u64, u64)>,
) -> agentrun_cp_placement::takes::StockView {
    agentrun_cp_placement::takes::StockView {
        pulse: pulse.clone(),
        quiet_after_ms: 7_500,
        silent_after_ms: 15_000,
        stock: stock
            .into_iter()
            .map(|(key, ready, creating)| {
                let held = agentrun_scheduling::WarmStock {
                    ready,
                    creating,
                    oldest_ready_age_secs: None,
                };
                (key, held)
            })
            .collect(),
        draining: false,
        pressure: agentrun_scheduling::PressureLevel::Normal,
        traffic_degraded: false,
    }
}

type ScriptedAnswer = (http::StatusCode, Vec<u8>, Vec<(String, String)>);

/// A transport that answers from a script, by origin, method and path (the query included), and
/// counts each call.
#[derive(Debug, Default)]
pub(crate) struct Scripted {
    answers: parking_lot::Mutex<HashMap<CallKey, ScriptedAnswer>>,
    calls: parking_lot::Mutex<Vec<Call>>,
    delay: parking_lot::Mutex<Option<std::time::Duration>>,
    /// The origins that take this long for every call.
    slow: parking_lot::Mutex<HashMap<String, std::time::Duration>>,
    lost: parking_lot::Mutex<std::collections::HashSet<CallKey>>,
    /// What the next calls meet, one each, before the answer that stands.
    once: parking_lot::Mutex<HashMap<CallKey, std::collections::VecDeque<Option<ScriptedAnswer>>>>,
}

impl Scripted {
    /// Answers `method path` at `origin` with `status` and `body`.
    pub(crate) fn answer(
        &self,
        origin: &str,
        method: &str,
        path: &str,
        status: u16,
        body: serde_json::Value,
    ) {
        self.answer_with(origin, method, path, status, body, &[]);
    }

    /// Answers with headers too.
    pub(crate) fn answer_with(
        &self,
        origin: &str,
        method: &str,
        path: &str,
        status: u16,
        body: serde_json::Value,
        headers: &[(&str, &str)],
    ) {
        self.answers.lock().insert(
            (origin.to_owned(), method.to_owned(), path.to_owned()),
            (
                http::StatusCode::from_u16(status).unwrap_or(http::StatusCode::OK),
                serde_json::to_vec(&body).unwrap_or_default(),
                headers
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                    .collect(),
            ),
        );
    }

    /// Answers an internal error body.
    pub(crate) fn refuse(
        &self,
        origin: &str,
        method: &str,
        path: &str,
        status: u16,
        code: &str,
        retryable: bool,
    ) {
        self.answer(
            origin,
            method,
            path,
            status,
            serde_json::json!({
                "code": code,
                "message": format!("refused: {code}"),
                "retryable": retryable,
                "request_id": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
            }),
        );
    }

    /// Answers one call of `method path` at `origin`, after those already told of.
    pub(crate) fn answer_once(
        &self,
        origin: &str,
        method: &str,
        path: &str,
        status: u16,
        body: serde_json::Value,
    ) {
        let answer = (
            http::StatusCode::from_u16(status).unwrap_or(http::StatusCode::OK),
            serde_json::to_vec(&body).unwrap_or_default(),
            Vec::new(),
        );
        self.next(origin, method, path, Some(answer));
    }

    /// Loses the answer of one call of `method path` at `origin`, after those already told of.
    pub(crate) fn lose_once(&self, origin: &str, method: &str, path: &str) {
        self.next(origin, method, path, None);
    }

    fn next(&self, origin: &str, method: &str, path: &str, answer: Option<ScriptedAnswer>) {
        let key = (origin.to_owned(), method.to_owned(), path.to_owned());
        self.once.lock().entry(key).or_default().push_back(answer);
    }

    /// Makes every call wait this long before it answers.
    pub(crate) fn delay(&self, wait: std::time::Duration) {
        *self.delay.lock() = Some(wait);
    }

    /// Makes every call of `origin` wait this long before it answers.
    pub(crate) fn slow(&self, origin: &str, wait: std::time::Duration) {
        self.slow.lock().insert(origin.to_owned(), wait);
    }

    /// Makes `method path` reach `origin` and lose its answer.
    pub(crate) fn lose(&self, origin: &str, method: &str, path: &str) {
        self.lost
            .lock()
            .insert((origin.to_owned(), method.to_owned(), path.to_owned()));
    }

    /// The calls of `method path` at `origin` so far.
    pub(crate) fn count(&self, origin: &str, method: &str, path: &str) -> usize {
        self.calls
            .lock()
            .iter()
            .filter(|(o, m, p, _)| o == origin && m == method && p == path)
            .count()
    }

    /// The calls at `origin` so far.
    pub(crate) fn calls_to(&self, origin: &str) -> usize {
        let calls = self.calls.lock();
        calls.iter().filter(|(o, ..)| o == origin).count()
    }

    /// The bodies of the calls of `method path` at `origin`, in order.
    pub(crate) fn bodies(&self, origin: &str, method: &str, path: &str) -> Vec<serde_json::Value> {
        self.calls
            .lock()
            .iter()
            .filter(|(o, m, p, _)| o == origin && m == method && p == path)
            .filter_map(|(_, _, _, body)| body.as_ref())
            .filter_map(|body| serde_json::from_slice(body).ok())
            .collect()
    }

    /// The body of the last call of `method path` at `origin`.
    pub(crate) fn last_body(
        &self,
        origin: &str,
        method: &str,
        path: &str,
    ) -> Option<serde_json::Value> {
        self.calls
            .lock()
            .iter()
            .rev()
            .find(|(o, m, p, _)| o == origin && m == method && p == path)
            .and_then(|(_, _, _, body)| body.as_ref())
            .and_then(|b| serde_json::from_slice(b).ok())
    }
}

impl crate::transport::PeerTransport for Scripted {
    fn send<'a>(
        &'a self,
        origin: &'a str,
        request: crate::transport::PeerRequest,
    ) -> crate::transport::BoxFuture<
        'a,
        Result<crate::transport::PeerReply, crate::transport::NoAnswer>,
    > {
        Box::pin(async move {
            let key = (
                origin.to_owned(),
                request.method.to_string(),
                request.path().to_string(),
            );
            self.calls.lock().push((
                key.0.clone(),
                key.1.clone(),
                key.2.clone(),
                request.body.clone(),
            ));
            let next = self
                .once
                .lock()
                .get_mut(&key)
                .and_then(std::collections::VecDeque::pop_front);
            if self.lost.lock().contains(&key) || matches!(next, Some(None)) {
                return Err(crate::transport::NoAnswer::Lost("reset".to_owned()));
            }
            // The answer is what the peer held as the call reached it, however late it arrives.
            let answer = match next.flatten() {
                Some(answer) => Some(answer),
                None => self.answers.lock().get(&key).cloned(),
            };
            let slow = self.slow.lock().get(origin).copied();
            let delay = slow.or(*self.delay.lock());
            if let Some(wait) = delay {
                if wait >= request.deadline {
                    tokio::time::sleep(request.deadline).await;
                    return Err(crate::transport::NoAnswer::Lost("timed out".to_owned()));
                }
                tokio::time::sleep(wait).await;
            }
            let Some((status, body, headers)) = answer else {
                return Err(crate::transport::NoAnswer::NeverSent(format!(
                    "nothing answers {key:?}"
                )));
            };
            let mut map = http::HeaderMap::new();
            for (k, v) in headers {
                if let (Ok(k), Ok(v)) = (
                    http::HeaderName::from_bytes(k.as_bytes()),
                    http::HeaderValue::from_str(&v),
                ) {
                    map.insert(k, v);
                }
            }
            Ok(crate::transport::PeerReply {
                status,
                headers: map,
                body: body.into(),
            })
        })
    }
}

/// A registry record of an admitted node.
pub(crate) fn node_record(
    node: &str,
    instance: agentrun_identity::Uuid,
    tag: &str,
    control: &str,
) -> internal::NodeRecord {
    internal::NodeRecord {
        instance: internal::NodeInstanceKey {
            node_id: node.to_owned(),
            instance_uid: instance,
        },
        node_tag: tag.to_owned(),
        control_address: control.to_owned(),
        data_plane_address: format!("https://{node}.data.test:443"),
        fact_address: Some(format!("https://{node}.facts.test:7443")),
        admitted: true,
        beat_interval_secs: 5,
        updated_at: 0,
        catalog: internal::NodeResourceCatalog {
            revision: 1,
            descriptors: Vec::new(),
        },
        capabilities: Vec::new(),
        allocatable: HashMap::new(),
        network: internal::NetworkCapability {
            egress_connect_v4: true,
            egress_connect_v6: false,
            nat64: false,
            native_guest_families: Default::default(),
            dns: true,
            mtu: 1500,
            probe_generation: 1,
            observed_at: 0,
            valid_until: 0,
        },
        cpu: internal::NodeCpuLabel {
            vendor: "v".to_owned(),
            family: "f".to_owned(),
            model: "m".to_owned(),
            meltdown: None,
            current_template: "t2".to_owned(),
            qualified_templates: Vec::new(),
        },
        restore_format: None,
        remote_memory: Vec::new(),
        rootfs: Vec::new(),
        peer: None,
    }
}

/// The internal error body of `code`.
pub(crate) fn error_body(code: &str) -> serde_json::Value {
    serde_json::json!({
        "code": code,
        "message": format!("refused: {code}"),
        "retryable": false,
        "request_id": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
    })
}

/// A node as the placement step sees it: its kind, the format it reads, its CPU templates and
/// whether it takes creates.
pub(crate) type Seen = (
    agentrun_scheduling::NodeKind,
    (&'static str, u64),
    &'static [&'static str],
    bool,
);

/// The node list of `nodes`, whose agents all speak wire 1.
pub(crate) fn cell(nodes: &[Seen]) -> NodeList {
    use agentrun_identity::{InstanceId, NodeId, NodeTag, Uuid};
    let node = |(i, (kind, (family, revision), templates, placeable)): (usize, &Seen)| {
        let traits = NodeTraits {
            kind: Some(*kind),
            cpu_templates: templates.iter().map(|t| (*t).to_owned()).collect(),
            restore_formats: vec![RestoreFormat {
                family: (*family).to_owned(),
                revision: *revision,
            }],
            agent_wire_majors: vec![1],
            ..NodeTraits::default()
        };
        std::sync::Arc::new(NodeSnapshot {
            placeable: *placeable,
            ..NodeSnapshot::open(
                NodeKey::new(
                    NodeId::parse(&format!("node-{i:03}")).unwrap(),
                    InstanceId::from_uuid(Uuid::from_bytes([1; 16])),
                ),
                NodeTag::from_value(1).unwrap(),
                std::sync::Arc::new(traits),
                ResourceVector::default(),
            )
        })
    };
    nodes.iter().enumerate().map(node).collect()
}

/// The table's entry of a node: its format, its CPU templates, the current one first, and the
/// memory it sells.
pub(crate) fn node(
    name: &str,
    format: Option<(&str, u64)>,
    templates: &[&str],
    memory_mib: u64,
) -> crate::nodes::NodeEntry {
    crate::nodes::NodeEntry {
        node_id: agentrun_identity::NodeId::parse(name).unwrap(),
        instance: agentrun_identity::Uuid::now_v7(),
        tag: agentrun_identity::NodeTag::parse("node0001").unwrap(),
        control_origin: format!("https://{name}.test"),
        data_plane_address: format!("https://{name}.data.test:443"),
        fact_address: None,
        peer: None,
        restore_format: format.map(|(f, r)| (f.to_owned(), r)),
        guest_link: None,
        cpu_templates: templates.iter().map(|t| (*t).to_owned()).collect(),
        kind: None,
        memory_bytes: memory_mib * MIB,
        captures_disks: true,
        guests: &agentrun_artifact_format::profile::LINUX,
        builds_toolkits: true,
    }
}

pub(crate) fn class(family: &str, revision: u64, template: &str) -> internal::NodeClass {
    internal::NodeClass {
        restore_format: internal::RestoreFormat {
            family: family.to_owned(),
            revision,
            virt: None,
            guest_link: None,
        },
        cpu_template: template.to_owned(),
    }
}

pub(crate) fn shape(adapter: u32) -> internal::GuestNetworkShape {
    internal::GuestNetworkShape {
        egress_mode: internal::EgressMode::Native,
        adapter_profile_version: adapter,
    }
}

/// A version with one startup checkpoint per `(class, network, built_at, ready)`.
pub(crate) fn version(
    startups: &[(internal::NodeClass, u32, i64, bool)],
) -> internal::StoreTemplateRecord {
    let mut record = internal::StoreTemplateRecord {
        owner: "t0a1b2c3".to_owned(),
        name: "python".to_owned(),
        version: 3,
        artifact_id: "art1-t0a1b2c3-019000000000800080000000000000aa".to_owned(),
        origin: "s3-main".to_owned(),
        ..internal::StoreTemplateRecord::default()
    };
    for (i, (class, adapter, built_at, ready)) in startups.iter().enumerate() {
        let artifact_id = format!("art1-t0a1b2c3-0190000{i}000080008000000000000000");
        record.startups.push(internal::TemplateStartup {
            artifact_id: artifact_id.clone(),
            vcpus: 2,
            mem_mib: 1024,
            network: shape(*adapter),
            class: class.clone(),
            built_at: *built_at,
            ..internal::TemplateStartup::default()
        });
        record
            .startup_artifacts
            .push(internal::InternalArtifactRecord {
                artifact_id,
                tenant_id: "t0a1b2c3".to_owned(),
                kind: internal::ArtifactKind::Snapshot,
                state: if *ready {
                    internal::ArtifactState::Ready
                } else {
                    internal::ArtifactState::Staging
                },
                manifest_digest: Some(format!("sha256:{}", "a".repeat(64))),
                compatibility_fingerprint: Some("fp".to_owned()),
                cpu_template: Some(class.cpu_template.clone()),
                restore_format: Some(class.restore_format.clone()),
                agent_wire: Some("1.0".to_owned()),
                boot_fingerprint: Some("boot".to_owned()),
                ready_revision: Some(1),
                durable_locations: vec!["origin://s3-main/x".to_owned()],
                ..internal::InternalArtifactRecord::default()
            });
    }
    record
}

/// The list the placement step keeps of these.
pub(crate) fn list<const N: usize>(facts: [Arc<NodeSnapshot>; N]) -> NodeList {
    facts.into_iter().collect()
}

/// The placement step's facts of `node`: placeable, reading `origins`, with `free_mib` free,
/// holding the template of `held` with `flags`.
pub(crate) fn facts(
    node: &crate::nodes::NodeEntry,
    origins: &[&str],
    free_mib: u64,
    held: Option<(&str, HoldingFlags)>,
) -> Arc<NodeSnapshot> {
    let traits = NodeTraits {
        kind: node.kind,
        capabilities: ["backend.firecracker", "guest.linux", "guest.linux.x86_64"]
            .map(str::to_owned)
            .to_vec(),
        cpu_templates: node.cpu_templates.clone(),
        restore_formats: node
            .restore_format
            .iter()
            .map(|(family, revision)| RestoreFormat {
                family: family.clone(),
                revision: *revision,
            })
            .collect(),
        agent_wire_majors: vec![1],
        origins: origins.iter().map(|o| (*o).to_owned()).collect(),
        ..NodeTraits::default()
    };
    let held = held.map(|(key, flags)| (Arc::from(key), Holding { flags, hash: 0 }));
    Arc::new(NodeSnapshot {
        holdings: Some(held.into_iter().collect()),
        ..NodeSnapshot::open(
            NodeKey::new(
                node.node_id.clone(),
                agentrun_identity::InstanceId::from_uuid(node.instance),
            ),
            agentrun_identity::NodeTag::from_value(1).unwrap(),
            Arc::new(traits),
            ResourceVector::of(&[
                (SANDBOX, 100),
                (NATIVE_NETWORK_SLOTS, 100),
                (VCPU, 64_000),
                (MEMORY, free_mib * MIB),
                (DISK, 1 << 40),
            ])
            .unwrap(),
        )
    })
}

/// What creates get where they name nothing, in the tests of this crate.
pub(crate) fn create_settings() -> CreateSettings {
    CreateSettings {
        wait_ceiling_secs: 30,
        margin: ReturnMargin::new(1_000, 3_000).unwrap(),
        default_vcpus: 1,
        default_mem_mib: 512,
        default_disk_mib: 1_024,
        default_ttl_secs: 300,
        resizable_vcpus_max: 8,
        classes: BTreeMap::from([(
            "latency_sensitive".to_owned(),
            ClassLimits {
                disk_mib_per_sec: Some(10),
                burst_secs: 30,
                ..ClassLimits::default()
            },
        )]),
        clock_skew_allowance: Duration::from_secs(1),
        default_network: default_network(),
    }
}

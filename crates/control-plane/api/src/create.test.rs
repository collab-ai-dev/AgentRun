use agentrun_cp_placement::engine::Reason;
use agentrun_error::{HttpStatus, OperationKind, PublicCode};
use agentrun_scheduling::{
    FailureClass, NodeErrorCode, NodeKey, NodeKind, RejectionCode, Unplaced,
};

use super::*;
use crate::testkit::{Seen, cell};

fn code(why: Reason) -> (PublicCode, HttpStatus, bool) {
    let answer = refusal(&why).public_answer(OperationKind::Create);
    (answer.code, answer.status, answer.retryable)
}

#[test]
fn every_unplaced_create_has_its_public_answer() {
    assert_eq!(
        code(Reason::QueueFull),
        (
            PublicCode::CapacityUnavailable,
            HttpStatus::TOO_MANY_REQUESTS,
            true
        ),
        "the tenant's own queue is full"
    );
    assert_eq!(code(Reason::QuotaExceeded).0, PublicCode::QuotaExceeded);
    assert_eq!(
        code(Reason::Unsupported).0,
        PublicCode::UnsupportedCombination
    );
    assert_eq!(
        code(Reason::Unplaced(Unplaced::OutcomeAmbiguous)),
        (
            PublicCode::CreateOutcomeAmbiguous,
            HttpStatus::INTERNAL_SERVER_ERROR,
            false
        )
    );
    assert_eq!(
        code(Reason::Failed {
            class: FailureClass::Ambiguous,
            code: NodeErrorCode::Ambiguous
        })
        .0,
        PublicCode::CreateOutcomeAmbiguous
    );
    assert_eq!(
        code(Reason::Failed {
            class: FailureClass::GuestFault,
            code: NodeErrorCode::GuestNotReady
        })
        .0,
        PublicCode::SandboxNotReady
    );
    assert_eq!(
        code(Reason::Unplaced(Unplaced::NoCapacity)),
        (
            PublicCode::CapacityUnavailable,
            HttpStatus::SERVICE_UNAVAILABLE,
            true
        )
    );
    assert_eq!(
        code(Reason::DeadlineExceeded).0,
        PublicCode::CapacityUnavailable
    );
    assert_eq!(
        code(Reason::Unplaced(Unplaced::SnapshotNotReady)).0,
        PublicCode::SnapshotNotReady
    );
    let rejected = Reason::Rejected {
        code: RejectionCode::InvalidRequest,
        detail: "/var/lib/agentrun/images/a1: the CPU template t2s of 10.0.0.7".to_owned(),
    };
    assert_eq!(code(rejected.clone()).0, PublicCode::InvalidRequest);
    let message = refusal(&rejected).public_message(OperationKind::Create);
    assert!(message.contains("under the request ID"), "{message}");
    for of_the_node in ["/var/lib", "t2s", "10.0.0.7"] {
        assert!(!message.contains(of_the_node), "{message}");
    }
}

#[test]
fn the_default_network_is_native_with_an_empty_selection() {
    let network = default_network();
    assert_eq!(network.egress_mode, public::EgressMode::Native);
    assert_eq!(network.adapter_profile_version, 1);
    assert!(network.policy.restrictions.is_empty());
    assert!(network.policy.grants.is_none());
    let value = serde_json::to_value(&network).unwrap();
    agentrun_api::models::NetworkInput::validate(&value).unwrap();
}

use agentrun_api::validate::Validated;

fn node(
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
        cpu_templates: templates.iter().map(|t| (*t).to_owned()).collect(),
        kind: None,
        memory_bytes: memory_mib * MIB,
    }
}

fn class(family: &str, revision: u64, template: &str) -> internal::NodeClass {
    internal::NodeClass {
        restore_format: internal::RestoreFormat {
            family: family.to_owned(),
            revision,
            virt: None,
        },
        cpu_template: template.to_owned(),
    }
}

fn shape(adapter: u32) -> internal::GuestNetworkShape {
    internal::GuestNetworkShape {
        egress_mode: internal::EgressMode::Native,
        adapter_profile_version: adapter,
    }
}

/// A version with one startup checkpoint per `(class, network, built_at, ready)`.
fn version(startups: &[(internal::NodeClass, u32, i64, bool)]) -> internal::StoreTemplateRecord {
    let mut record = internal::StoreTemplateRecord {
        owner: "t0a1b2c3".to_owned(),
        name: "python".to_owned(),
        version: 3,
        ..internal::StoreTemplateRecord::default()
    };
    for (i, (class, adapter, built_at, ready)) in startups.iter().enumerate() {
        let artifact_id = format!("art1-t0a1b2c3-0190000{i}-0000-8000-8000-000000000000");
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
                durable_locations: vec!["s3://bucket/x".to_owned()],
                ..internal::InternalArtifactRecord::default()
            });
    }
    record
}

/// `count` nodes alike.
fn alike<T: Clone>(count: usize, node: T) -> Vec<T> {
    vec![node; count]
}

#[test]
fn a_startup_restore_takes_the_class_most_nodes_restore_under_its_network() {
    use NodeKind::Hardware;
    let a = class("fc", 2, "t2");
    let b = class("fc", 1, "t3");
    let record = version(&[
        (a.clone(), 1, 10, true),
        (b.clone(), 1, 20, true),
        (b, 2, 30, true),
        (a.clone(), 1, 40, false),
    ]);
    assert!(has_ready_startup(&record));
    let n1: Seen = (Hardware, ("fc", 2), &["t2"], true);
    let n2: Seen = (Hardware, ("fc", 3), &["t2", "t3"], true);
    let n3: Seen = (Hardware, ("fc", 1), &["t3"], true);
    let pick = |adapter, nodes: &[Seen]| {
        pick_startup(&record, &shape(adapter), VirtRequirement::Any, || {
            cell(nodes)
        })
        .map(|(picked, ready)| {
            assert_eq!(ready.artifact_id, picked.artifact_id);
            picked.built_at
        })
    };
    // A newer revision of the family restores a checkpoint, an older one does not. Two nodes
    // restore each: the newest of equals.
    assert_eq!(pick(1, &[n1, n2, n3]), Ok(20));
    assert_eq!(pick(1, &[n1, n2]), Ok(10), "two nodes over one");
    // A node that drains counts for nothing.
    let drains = |(kind, format, templates, _): Seen| -> Seen { (kind, format, templates, false) };
    let moving = [alike(60, drains(n1)), alike(40, n3)].concat();
    assert_eq!(pick(1, &moving), Ok(20));
    assert_eq!(pick(1, &[drains(n1), drains(n3)]), Err(NoStartup::NoNode));
    assert_eq!(
        pick(9, &[n1]),
        Err(NoStartup::Shape {
            asked: shape(9),
            prepared: shape(1),
        })
    );

    let answer = |none: NoStartup| none.refusal(&record).public_answer(OperationKind::Create);
    let none = answer(NoStartup::NoNode);
    assert_eq!(none.code, PublicCode::SnapshotNotRestorable);
    assert!(none.retryable);
    let other_shape = pick(9, &[n1]).unwrap_err().refusal(&record);
    assert_eq!(
        other_shape.public_answer(OperationKind::Create).code,
        PublicCode::UnsupportedCombination
    );
    let text = other_shape.to_string();
    assert!(
        text.contains("native/1") && text.contains("native/9"),
        "{text}"
    );

    let staged = version(&[(a, 1, 1, false)]);
    assert!(!has_ready_startup(&staged));
    let of = |record| {
        pick_startup(record, &shape(1), VirtRequirement::Any, || {
            panic!("no node is looked at")
        })
        .unwrap_err()
    };
    assert_eq!(of(&staged), NoStartup::NotReady);
    assert_eq!(of(&version(&[])), NoStartup::NeverPrepared);
    assert_eq!(
        answer(NoStartup::NotReady).code,
        PublicCode::SnapshotNotReady
    );
}

#[test]
fn a_tenant_bound_to_a_kind_of_node_restores_a_checkpoint_of_that_kind() {
    use NodeKind::{Hardware, Pvm};
    let kind = |virt, revision| {
        let mut class = class("fc", revision, "t2");
        class.restore_format.virt = Some(virt);
        class
    };
    let hardware = (kind(internal::Virt::Hardware, 1), 1, 10, true);
    let pvm = (kind(internal::Virt::Pvm, 2), 1, 20, true);
    let nodes = [
        alike::<Seen>(90, (Hardware, ("fc", 1), &["t2"], true)),
        alike(10, (Pvm, ("fc", 2), &["t2"], true)),
    ]
    .concat();
    let both = version(&[hardware.clone(), pvm]);
    let pick = |record: &_, virt| {
        pick_startup(record, &shape(1), virt, || cell(&nodes)).map(|(picked, _)| picked.built_at)
    };
    assert_eq!(pick(&both, VirtRequirement::Pvm), Ok(20));
    assert_eq!(pick(&both, VirtRequirement::Hardware), Ok(10));
    // Only the tenant's kind is named, and the owner is told where to prepare one.
    let one = version(&[hardware]);
    let none = pick(&one, VirtRequirement::Pvm).unwrap_err();
    assert_eq!(none, NoStartup::Kind(VirtRequirement::Pvm));
    let refused = none.refusal(&one);
    let answer = refused.public_answer(OperationKind::Create);
    assert_eq!(answer.code, PublicCode::SnapshotNotReady);
    assert!(refused.to_string().contains("of a pvm node"), "{refused}");
    // One alone is taken without a look at the nodes.
    let alone = pick_startup(&one, &shape(1), VirtRequirement::Any, || {
        panic!("no node is looked at")
    });
    assert_eq!(alone.unwrap().0.built_at, 10);
}

#[test]
fn of_checkpoints_as_many_nodes_restore_every_replica_takes_the_same() {
    let mut record = version(&[
        (class("fc", 1, "t1"), 1, 30, true),
        (class("fc", 1, "t2"), 1, 30, true),
        (class("fc", 1, "t3"), 1, 20, true),
    ]);
    let nodes: [Seen; 1] = [(NodeKind::Hardware, ("fc", 1), &["t1", "t2", "t3"], true)];
    let pick = |record: &internal::StoreTemplateRecord| {
        pick_startup(record, &shape(1), VirtRequirement::Any, || cell(&nodes))
            .unwrap()
            .0
            .artifact_id
    };
    let id = |i: usize| record.startups[i].artifact_id.clone();
    let (first, last) = (id(0), id(2));
    // Built at one time: the lower ID, in whatever order the record lists them.
    assert_eq!(pick(&record), first);
    record.startups.reverse();
    assert_eq!(pick(&record), first);
    // One that became ready later goes before one built later.
    let artifact = record
        .startup_artifacts
        .iter_mut()
        .find(|a| a.artifact_id == last)
        .unwrap();
    artifact.ready_revision = Some(2);
    assert_eq!(pick(&record), last);
}

#[test]
fn a_version_whose_checkpoint_is_its_source_s_carries_its_memory() {
    let mut record = version(&[(class("fc", 1, "t2"), 1, 10, true)]);
    record.startups[0].producer = internal::TemplateStartupProducer::Start;
    assert!(!carries_source_memory(&record));
    record.startups[0].producer = internal::TemplateStartupProducer::Source;
    assert!(carries_source_memory(&record));
}

#[test]
fn a_startup_build_runs_on_the_node_with_the_most_memory_of_a_class_the_version_may_take() {
    let record = version(&[(class("fc", 1, "t1"), 1, 1, true)]);
    let small = node("nodea", Some(("fc", 1)), &["t1"], 2048);
    let large = node("nodeb", Some(("fc", 1)), &["t2"], 8192);
    let classless = node("nodec", None, &["t1"], 65536);
    let picked = pick_build_node(
        &record,
        &[&small, &large, &classless],
        &NodeList::default(),
        1024 * MIB,
    )
    .unwrap();
    assert_eq!(picked.node_id, large.node_id);
    let picked =
        pick_build_node(&record, &[&small, &large], &NodeList::default(), 4096 * MIB).unwrap();
    assert_eq!(picked.node_id, large.node_id);
    let refused =
        pick_build_node(&record, &[&small], &NodeList::default(), 4096 * MIB).unwrap_err();
    assert_eq!(
        refused.public_answer(OperationKind::Other).code,
        PublicCode::CapacityUnavailable
    );

    // A version of eight classes builds only on a node of one of them.
    let full: Vec<_> = (0..STARTUP_CLASSES_MAX)
        .map(|i| (class("fc", 1, &format!("t{i}")), 1, 1, true))
        .collect();
    let record = version(&full);
    let ninth = node("noded", Some(("fc", 1)), &["t9"], 8192);
    let picked = pick_build_node(&record, &[&small, &ninth], &NodeList::default(), MIB).unwrap();
    assert_eq!(
        picked.node_id, small.node_id,
        "t1 is held, t9 would be a ninth"
    );
    let refused = pick_build_node(&record, &[&ninth], &NodeList::default(), MIB).unwrap_err();
    assert_eq!(
        refused.public_answer(OperationKind::Other).code,
        PublicCode::InvalidRequest
    );
}

/// The list the placement step keeps of these.
fn list<const N: usize>(facts: [Arc<agentrun_scheduling::NodeSnapshot>; N]) -> NodeList {
    facts.into_iter().collect()
}

/// The placement step's facts of `node`: placeable, reading `origins`, with `free_mib` free,
/// holding the template of `held` with `flags`.
fn facts(
    node: &crate::nodes::NodeEntry,
    origins: &[&str],
    free_mib: u64,
    held: Option<(&str, agentrun_scheduling::HoldingFlags)>,
) -> Arc<agentrun_scheduling::NodeSnapshot> {
    use agentrun_scheduling::{Holding, NodeSnapshot, NodeTraits};
    let traits = NodeTraits {
        cpu_templates: node.cpu_templates.clone(),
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
            ResourceVector::of(&[(MEMORY, free_mib * MIB)]).unwrap(),
        )
    })
}

#[test]
fn a_startup_build_runs_nearest_the_template_s_bytes_then_on_the_most_free_memory() {
    use agentrun_scheduling::HoldingFlags;

    let mut record = version(&[(class("fc", 1, "t1"), 1, 1, true)]);
    record.artifact_id = "art1-t0a1b2c3-01900000-0000-8000-8000-0000000000aa".to_owned();
    record.origin = "s3-main".to_owned();
    let key = record.artifact_id.clone();
    let realized = HoldingFlags {
        realized: true,
        ..HoldingFlags::default()
    };
    let registered = HoldingFlags::default();
    let a = node("nodea", Some(("fc", 1)), &["t1"], 65536);
    let b = node("nodeb", Some(("fc", 1)), &["t1"], 4096);
    let c = node("nodec", Some(("fc", 1)), &["t1"], 4096);
    let nodes = [&a, &b, &c];

    // The node that holds the template realized, though another has more free memory.
    let view = list([
        facts(&a, &["s3-main"], 8192, None),
        facts(&b, &["s3-main"], 2048, Some((&key, realized))),
        facts(&c, &["s3-main"], 4096, Some((&key, registered))),
    ]);
    let picked = pick_build_node(&record, &nodes, &view, 1024 * MIB).unwrap();
    assert_eq!(picked.node_id, b.node_id);

    // At one distance, the most free memory; the table's sold memory counts for nothing.
    let view = list([
        facts(&a, &["s3-main"], 2048, Some((&key, registered))),
        facts(&b, &["s3-main"], 3072, Some((&key, registered))),
        facts(&c, &["s3-main"], 1024, None),
    ]);
    let picked = pick_build_node(&record, &nodes, &view, 1024 * MIB).unwrap();
    assert_eq!(picked.node_id, b.node_id);

    // A node with too little free memory, one that does not read the origin, one that is not
    // placeable, and one the view does not show are not taken.
    let mut draining = (*facts(&a, &["s3-main"], 8192, Some((&key, realized)))).clone();
    draining.placeable = false;
    let view = list([
        Arc::new(draining),
        facts(&b, &["s3-other"], 8192, Some((&key, realized))),
        facts(&c, &["s3-main"], 512, Some((&key, realized))),
    ]);
    let refused = pick_build_node(&record, &nodes, &view, 1024 * MIB).unwrap_err();
    assert_eq!(
        refused.public_answer(OperationKind::Other).code,
        PublicCode::CapacityUnavailable
    );
    let view = list([facts(&c, &["s3-main"], 2048, None)]);
    let picked = pick_build_node(&record, &[&a, &c], &view, 1024 * MIB).unwrap();
    assert_eq!(
        picked.node_id, c.node_id,
        "a node the view lacks is not taken"
    );

    // Another incarnation of a node is not the node of the table.
    let mut old = a.clone();
    old.instance = agentrun_identity::Uuid::now_v7();
    let view = list([facts(&old, &["s3-main"], 8192, Some((&key, realized)))]);
    assert!(pick_build_node(&record, &[&a], &view, 1024 * MIB).is_err());
}

fn catalog(states: &[(&str, &str, internal::StoreToolkitState)]) -> Toolkits {
    Toolkits::from(internal::StoreToolkitCatalog {
        revision: 1,
        toolkits: states
            .iter()
            .map(|(id, tenant, state)| internal::StoreToolkit {
                id: (*id).to_owned(),
                tenant_id: (*tenant).to_owned(),
                state: *state,
                digest: Some(format!("sha256:{}", "c".repeat(64))),
                size_bytes: Some(8192),
                // The build of `kb` stored its image as a copy the catalog names.
                copy: (*id == "kb").then(|| "0190d0b1000070008000000000000002".to_owned()),
                ..internal::StoreToolkit::default()
            })
            .collect(),
        hosts: Vec::new(),
    })
}

fn mount(toolkit: &str, path: &str) -> public::ToolkitMountRequest {
    public::ToolkitMountRequest {
        toolkit: toolkit.to_owned(),
        path: path.to_owned(),
        mode: None,
    }
}

#[test]
fn a_create_s_toolkit_mounts_are_the_caller_s_ready_toolkits_in_order() {
    let tenant = TenantId::parse("t0a1b2c3").unwrap();
    let toolkits = catalog(&[
        ("ka", "t0a1b2c3", internal::StoreToolkitState::Ready),
        ("kb", "t0a1b2c3", internal::StoreToolkitState::Ready),
        ("kc", "t0a1b2c3", internal::StoreToolkitState::Building),
        ("kd", "t0a1b2c3", internal::StoreToolkitState::Failed),
        ("ke", "t0b1c2d3", internal::StoreToolkitState::Ready),
    ]);
    let mut rw = mount("kb", "/opt/b");
    rw.mode = Some(public::ToolkitMountMode::Rw);
    let mounts = toolkit_mounts(tenant, &[mount("ka", "/opt/a"), rw], &toolkits).unwrap();
    assert_eq!(
        mounts.iter().map(|m| (m.index, m.mode)).collect::<Vec<_>>(),
        [
            (0, internal::NodeToolkitMountMode::Ro),
            (1, internal::NodeToolkitMountMode::Rw)
        ]
    );
    assert_eq!(mounts[0].size_bytes, 8192);
    // A mount carries the copy its toolkit's build stored: the origin is read only at a copy.
    assert_eq!(
        mounts.iter().map(|m| m.copy.as_deref()).collect::<Vec<_>>(),
        [None, Some("0190d0b1000070008000000000000002")]
    );
    let answer = |id: &str| {
        toolkit_mounts(tenant, &[mount(id, "/opt/x")], &toolkits)
            .unwrap_err()
            .public_answer(OperationKind::Create)
    };
    let building = answer("kc");
    assert_eq!(building.code, PublicCode::LifecycleConflict);
    assert!(building.retryable, "another replica may read it ready");
    let failed = answer("kd");
    assert_eq!(failed.code, PublicCode::LifecycleConflict);
    assert!(!failed.retryable);
    assert_eq!(answer("ke").code, PublicCode::NotFound);
    assert_eq!(answer("kz").code, PublicCode::NotFound);
    let twice = toolkit_mounts(
        tenant,
        &[mount("ka", "/opt/a"), mount("ka", "/opt/b")],
        &toolkits,
    )
    .unwrap_err();
    assert_eq!(
        twice.public_answer(OperationKind::Create).code,
        PublicCode::InvalidRequest
    );
    let nine: Vec<_> = (0..=TOOLKIT_MOUNTS_MAX)
        .map(|i| mount("ka", &format!("/opt/{i}")))
        .collect();
    assert!(toolkit_mounts(tenant, &nine, &toolkits).is_err());
}

fn configured_boot() -> Start {
    Start {
        start: internal::NodeStart::NodeBootConfigured(internal::NodeBootConfigured {
            kind: internal::node_boot_configured::Kind::BootConfigured,
            template_ref: "base".to_owned(),
            application: None,
            mounts: None,
            live_fs: None,
            toolkit_mounts: None,
            export_path: None,
            warm: None,
            vcpus_max: None,
            mem_resize: None,
        }),
        vcpus: 1,
        mem_mib: 512,
        disk_mib: 1_024,
        served_from: public::ServedFrom::Template,
        needs: Needs::default(),
        template: None,
    }
}

fn create_with(mounts: serde_json::Value, live_fs: bool) -> public::CreateSandboxRequest {
    let mut request = serde_json::json!({
        "source": {"kind": "boot", "template": "base"},
        "mounts": mounts,
    });
    if live_fs {
        request["live_fs"] = serde_json::json!({"delivery": "nfs", "capture": "detach_on_pause"});
    }
    serde_json::from_value(request).unwrap()
}

#[test]
fn a_create_names_live_fs_exactly_when_it_names_a_provider_s_mount() {
    let scratch = serde_json::json!({
        "name": "data",
        "guest_path": "/data",
        "source": {"kind": "ephemeral", "size_bytes": 67_108_864, "fs": "ext4"},
        "snapshot_policy": "excluded"
    });
    let volume = serde_json::json!({
        "name": "vol",
        "guest_path": "/vol",
        "source": {"kind": "provider", "provider": "fs", "volume": "v1", "access": "exclusive"},
        "snapshot_policy": "excluded"
    });

    // A scratch disk alone: no policy, no placement constraint.
    let mut start = configured_boot();
    bind_mounts(
        &mut start,
        &create_with(serde_json::json!([scratch.clone()]), false),
    )
    .unwrap();
    let internal::NodeStart::NodeBootConfigured(boot) = &start.start else {
        panic!("not a boot");
    };
    assert!(boot.live_fs.is_none());
    assert_eq!(boot.mounts.as_ref().map(Vec::len), Some(1));
    assert!(start.needs.mounts.is_empty());

    // A scratch disk beside a provider's volume, with its policy: one placement constraint.
    let mut start = configured_boot();
    bind_mounts(
        &mut start,
        &create_with(serde_json::json!([scratch.clone(), volume.clone()]), true),
    )
    .unwrap();
    assert_eq!(start.needs.mounts.len(), 1);

    // A scratch disk with a policy, and a volume without one, are invalid.
    for (mounts, live_fs) in [
        (serde_json::json!([scratch]), true),
        (serde_json::json!([volume]), false),
    ] {
        let error = bind_mounts(&mut configured_boot(), &create_with(mounts, live_fs)).unwrap_err();
        assert!(
            matches!(
                &error,
                ApiError::Refused { answer, .. } if answer.code == PublicCode::InvalidRequest
            ),
            "{error}"
        );
    }
}

#[test]
fn a_take_of_stock_carries_the_boot_s_mounts_and_their_policy() {
    let volume = serde_json::json!({
        "name": "vol",
        "guest_path": "/vol",
        "source": {"kind": "provider", "provider": "fs", "volume": "v1", "access": "exclusive"},
        "snapshot_policy": "excluded"
    });
    let scratch = serde_json::json!({
        "name": "data",
        "guest_path": "/data",
        "source": {"kind": "ephemeral", "size_bytes": 67_108_864, "fs": "ext4"},
        "snapshot_policy": "excluded"
    });
    let request = create_with(serde_json::json!([volume]), true);
    // A create of providers' volumes alone may take stock; one with a scratch disk boots.
    assert!(warm::stock_carries(request.mounts.as_deref()));
    assert!(warm::stock_carries(None));
    assert!(!warm::stock_carries(
        create_with(serde_json::json!([scratch, volume]), true)
            .mounts
            .as_deref()
    ));

    let mut start = configured_boot();
    bind_mounts(&mut start, &request).unwrap();
    let (mounts, live_fs) = live_mounts_of(&start.start);
    assert_eq!(mounts.as_ref().map(Vec::len), Some(1));
    assert_eq!(mounts.unwrap()[0].name, "vol");
    assert!(
        live_fs.is_some(),
        "the take carries the policy the create named"
    );
    // A restore that binds no mount carries none.
    let restore = internal::NodeStart::NodeRestoreStartupLocal(internal::NodeRestoreStartupLocal {
        kind: internal::node_restore_startup_local::Kind::RestoreStartupLocal,
        template_ref: "base".to_owned(),
        application: None,
        warm: None,
        mounts: None,
        live_fs: None,
        toolkit_mounts: None,
        export_path: None,
    });
    assert_eq!(live_mounts_of(&restore), (None, None));
}

#[test]
fn a_cache_bound_on_an_uncached_mount_is_refused() {
    let volume = |access: &str, extra: serde_json::Value| {
        let mut mount = serde_json::json!({
            "name": "vol",
            "guest_path": "/vol",
            "source": {"kind": "provider", "provider": "fs", "volume": "v1", "access": access},
            "snapshot_policy": "excluded"
        });
        for (key, value) in extra.as_object().unwrap() {
            mount[key] = value.clone();
        }
        mount
    };
    let refused = |request: &public::CreateSandboxRequest, naming: &str| {
        let error = bind_mounts(&mut configured_boot(), request).unwrap_err();
        assert!(
            matches!(
                &error,
                ApiError::Refused { answer, message, .. }
                    if answer.code == PublicCode::InvalidRequest && message.contains(naming)
            ),
            "{error}"
        );
    };

    // A cached mount takes its bounds through to the node.
    let bounded =
        serde_json::json!({"cache": true, "cache_secs": 600, "cache_lookups": "positive"});
    let mut start = configured_boot();
    bind_mounts(
        &mut start,
        &create_with(serde_json::json!([volume("exclusive", bounded)]), true),
    )
    .unwrap();
    let (mounts, _) = live_mounts_of(&start.start);
    let mount = &mounts.unwrap()[0];
    assert_eq!(mount.cache_secs, Some(600));
    assert_eq!(
        mount.cache_lookups,
        Some(internal::NodeMountCacheLookups::Positive)
    );
    // A read_only mount is cached unless it says otherwise.
    bind_mounts(
        &mut configured_boot(),
        &create_with(
            serde_json::json!([volume("read_only", serde_json::json!({"cache_secs": 1}))]),
            true,
        ),
    )
    .unwrap();

    for (access, extra) in [
        (
            "exclusive",
            serde_json::json!({"cache": false, "cache_secs": 60}),
        ),
        ("exclusive", serde_json::json!({"cache_lookups": "all"})),
        (
            "read_only",
            serde_json::json!({"cache": false, "cache_lookups": "positive"}),
        ),
        ("shared_write", serde_json::json!({"cache_secs": 60})),
    ] {
        refused(
            &create_with(serde_json::json!([volume(access, extra)]), true),
            "not cached",
        );
    }
    for secs in [0, 3_601] {
        refused(
            &create_with(
                serde_json::json!([volume("read_only", serde_json::json!({"cache_secs": secs}))]),
                true,
            ),
            "cache_secs",
        );
    }

    // The hold budget is 1 ms to 600 s.
    let mut request = create_with(
        serde_json::json!([volume("exclusive", serde_json::json!({}))]),
        true,
    );
    request.live_fs.as_mut().unwrap().hold_budget_ms = Some(600_001);
    refused(&request, "hold_budget_ms");
    request.live_fs.as_mut().unwrap().hold_budget_ms = Some(600_000);
    let mut start = configured_boot();
    bind_mounts(&mut start, &request).unwrap();
    assert_eq!(
        live_mounts_of(&start.start).1.unwrap().hold_budget_ms,
        Some(600_000)
    );
}

#[test]
fn a_request_narrows_the_source_lists_of_its_tenant_and_never_widens_them() {
    use public::{RemoteMemoryBackend::Device, RootfsRealization as Root};
    let mut policy = crate::testkit::policy("tenant01", 1, false);
    policy.remote_memory = vec![internal::RemoteMemoryBackend::Device];
    policy.rootfs = vec![internal::RootfsRealization::Assembled];
    let asked = |memory: Option<&[public::RemoteMemoryBackend]>, root: Option<&[Root]>| {
        narrowed(&policy, memory, root)
    };
    let all = (policy.remote_memory.clone(), policy.rootfs.clone());
    assert_eq!(asked(None, None).unwrap(), all);
    assert_eq!(
        asked(Some(&[Device]), Some(&[Root::Assembled])).unwrap(),
        all
    );
    // One of two is allowed: a request that names both is refused, not cut to the one.
    let error = asked(None, Some(&[Root::Served, Root::Assembled])).unwrap_err();
    assert_eq!(
        error.public_code(OperationKind::Create),
        PublicCode::InvalidRequest
    );
    let message = error.public_message(OperationKind::Create);
    assert!(message.contains("served"), "{message}");
}

#[test]
fn a_start_from_a_template_names_no_source_lists() {
    let policy = crate::testkit::policy("tenant01", 1, false);
    let source = |from: serde_json::Value, root: bool| -> public::CreateSource {
        let mut source =
            serde_json::json!({"kind": "restore", "from": from, "template": "team/base"});
        if root {
            source["root"] = serde_json::json!(["served"]);
        }
        serde_json::from_value(source).unwrap()
    };
    let startup = serde_json::json!({"kind": "startup"});
    let snapshot = serde_json::json!({"kind": "snapshot",
        "snapshot": "art1-tenant01-0190f000aaaa7bbb8ccc000000000001"});
    assert!(narrowed_sources(&policy, &source(startup.clone(), false)).is_ok());
    assert!(narrowed_sources(&policy, &source(startup, true)).is_err());
    assert!(narrowed_sources(&policy, &source(snapshot, true)).is_ok());
}

#[tokio::test(start_paused = true)]
async fn a_lookup_that_does_not_end_is_a_retryable_refusal_and_its_own_answer_passes() {
    let share = Duration::from_millis(500);
    let answer = answered_within(share, async { Ok(7) }).await.unwrap();
    assert_eq!(answer, 7);
    let own = answered_within::<()>(share, async { Err(invalid("a rule")) }).await;
    assert_eq!(own.unwrap_err().to_string(), invalid("a rule").to_string());

    let began = tokio::time::Instant::now();
    let late = answered_within::<()>(share, std::future::pending())
        .await
        .unwrap_err();
    assert_eq!(began.elapsed(), share);
    let answer = late.public_answer(OperationKind::Create);
    assert!(answer.retryable, "{answer:?}");
}

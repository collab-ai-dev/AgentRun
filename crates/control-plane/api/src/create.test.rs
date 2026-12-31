use agentrun_cp_placement::engine::Reason;
use agentrun_error::{HttpStatus, OperationKind, PublicCode};
use agentrun_scheduling::{FailureClass, NodeErrorCode, NodeKind, RejectionCode, Unplaced};

use super::*;
use crate::testkit::{Seen, cell, class, facts, list, node, shape, version};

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
            code: NodeErrorCode::Ambiguous,
            told: String::new(),
        })
        .0,
        PublicCode::CreateOutcomeAmbiguous
    );
    assert_eq!(
        code(Reason::Failed {
            class: FailureClass::GuestFault,
            code: NodeErrorCode::GuestNotReady,
            told: String::new(),
        })
        .0,
        PublicCode::SandboxNotReady
    );
    // The tenant's own guest said why, and the tenant reads it.
    let told = refusal(&Reason::Failed {
        class: FailureClass::GuestFault,
        code: NodeErrorCode::StartFailed,
        told: "the application exited 3".to_owned(),
    });
    assert!(
        told.public_message(agentrun_error::OperationKind::Create)
            .contains("exited 3")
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
        detail: "offer_invalid_or_expired is not legal in direct_create: gone".to_owned(),
        by_node: true,
    };
    assert_eq!(code(rejected.clone()).0, PublicCode::InvalidRequest);
    // The 400 names a node's code and not its words, and says why the server refuses a create.
    assert_eq!(
        refusal(&rejected).to_string(),
        "the create was refused: invalid_request"
    );
    assert_eq!(
        refusal(&Reason::rejected("the create asks for no resource")).to_string(),
        "the create was refused: the create asks for no resource"
    );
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

#[test]
fn a_template_of_one_shape_boots_at_it_and_at_no_other() {
    let settings = crate::testkit::create_settings();
    let mut record = version(&[]);
    let shape = |record: &internal::StoreTemplateRecord, vcpus, mem_mib| {
        settings.boot_shape(Some(record), vcpus, mem_mib)
    };
    let defaults = (settings.default_vcpus, settings.default_mem_mib);
    assert_eq!(settings.boot_shape(None, None, None).unwrap(), defaults);
    assert_eq!(
        shape(&record, None, Some(2_048)).unwrap(),
        (defaults.0, 2_048)
    );
    assert!(shape(&record, Some(0), None).is_err());

    let mut firmware = internal::TemplateFirmwareBoot {
        vm_shape: Some(internal::TemplateVmShape::new(4, 8_192)),
        ..internal::TemplateFirmwareBoot::default()
    };
    let runtime = |boot: &internal::TemplateFirmwareBoot| {
        Some(internal::TemplateRuntime {
            boot: internal::TemplateRuntimeBoot::TemplateFirmwareBoot(boot.clone()),
            ..internal::TemplateRuntime::default()
        })
    };
    record.runtime = runtime(&firmware);
    // A create that names none gets it, not the defaults of the cell.
    assert_eq!(shape(&record, None, None).unwrap(), (4, 8_192));
    assert_eq!(shape(&record, Some(4), Some(8_192)).unwrap(), (4, 8_192));
    for (vcpus, mem_mib) in [(Some(2), None), (None, Some(4_096)), (Some(4), Some(1))] {
        let refused = shape(&record, vcpus, mem_mib).unwrap_err();
        assert_eq!(
            refused.public_code(OperationKind::Create),
            PublicCode::UnsupportedCombination
        );
        assert!(refused.to_string().contains("4 vCPUs and 8192 MiB"));
    }
    firmware.vm_shape = None;
    record.runtime = runtime(&firmware);
    assert_eq!(shape(&record, None, None).unwrap(), defaults);
}

#[test]
fn replicas_that_mean_the_same_by_a_bare_create_have_one_fingerprint() {
    let own = crate::testkit::create_settings();
    assert_eq!(own.fingerprint(), own.clone().fingerprint());
    assert!((0..1 << 48).contains(&own.fingerprint()));
    // How long a replica waits is its own affair.
    let mut patient = own.clone();
    patient.wait_ceiling_secs = 600;
    assert_eq!(patient.fingerprint(), own.fingerprint());
    let changes: [fn(&mut CreateSettings); 4] = [
        |settings| settings.default_mem_mib = 1_024,
        |settings| settings.default_ttl_secs = 600,
        |settings| settings.default_network.adapter_profile_version = 2,
        |settings| {
            if let Some(class) = settings.classes.values_mut().next() {
                class.disk_mib_per_sec = Some(20);
            }
        },
    ];
    for change in changes {
        let mut other = own.clone();
        change(&mut other);
        assert_ne!(other.fingerprint(), own.fingerprint());
    }
}

use agentrun_api::validate::Validated;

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
        let nodes = || cell(nodes);
        pick_startup(&record, &shape(adapter), VirtRequirement::Any, nodes, |_| 0).map(
            |(picked, ready)| {
                assert_eq!(ready.artifact_id, picked.artifact_id);
                picked.built_at
            },
        )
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
        let nodes = || panic!("no node is looked at");
        pick_startup(record, &shape(1), VirtRequirement::Any, nodes, |_| 0).unwrap_err()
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
        let picked = pick_startup(record, &shape(1), virt, || cell(&nodes), |_| 0);
        picked.map(|(picked, _)| picked.built_at)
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
    let nodes = || panic!("no node is looked at");
    let alone = pick_startup(&one, &shape(1), VirtRequirement::Any, nodes, |_| 0);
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
        let nodes = || cell(&nodes);
        pick_startup(record, &shape(1), VirtRequirement::Any, nodes, |_| 0)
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

/// All stock of a profile is built again when its class changes, so a cell of two kinds of nodes
/// changes it once, however its nodes come and go.
#[test]
fn stock_keeps_its_class_until_far_fewer_nodes_restore_it() {
    let record = version(&[
        (class("fc", 1, "old"), 1, 10, true),
        (class("fc", 1, "new"), 1, 20, true),
    ]);
    let node = |template: &'static [&'static str]| -> Seen {
        (NodeKind::Hardware, ("fc", 1), template, true)
    };
    // What a replica takes that sees so many nodes of each, with the stock there is of either.
    let pick = |old: usize, new: usize, stock: [u64; 2]| {
        let nodes = [alike(old, node(&["old"])), alike(new, node(&["new"]))].concat();
        let held = |startup: &internal::TemplateStartup| stock[usize::from(startup.built_at == 20)];
        let nodes = || cell(&nodes);
        let picked = pick_startup(&record, &shape(1), VirtRequirement::Any, nodes, held);
        picked.unwrap().0.built_at
    };
    let of = |built_at: i64| if built_at == 10 { [5, 0] } else { [0, 5] };

    // New nodes join a cell of ten old ones, one after the other, and the old ones then leave.
    let joins = (0..=20).map(|new| (10, new));
    let leaves = (0..10).rev().map(|old| (old, 20));
    let (mut now, mut changes) = (10, Vec::new());
    for (old, new) in joins.chain(leaves) {
        let next = pick(old, new, of(now));
        if next != now {
            changes.push((old, new));
        }
        now = next;
    }
    assert_eq!((now, changes), (20, vec![(10, 14)]));

    // One node leaves a cell of as many of each, and returns: whichever class the stock is of.
    for class in [10, 20] {
        for (old, new) in [(10, 10), (9, 10), (10, 9), (10, 10)] {
            assert_eq!(pick(old, new, of(class)), class, "{old} old, {new} new");
        }
    }
    // Where both have stock, the one with more of it stays, and the other's is given up.
    assert_eq!(pick(10, 11, [3, 2]), 10);
    assert_eq!(pick(11, 10, [2, 3]), 20);
    // Without stock the most nodes decide.
    assert_eq!(pick(9, 10, [0, 0]), 20);
    assert_eq!(pick(10, 9, [0, 0]), 10);
}

/// A cell's eleven nodes are replaced two at a time, the new ones start once more, and two replicas
/// answer in turn, one of them some steps behind the other. The warm controller makes stock of a class that two answers in a row
/// name, and ends that of a class that two in a row do not: the stock turns over once.
#[test]
fn a_rolling_replacement_builds_the_stock_again_once() {
    let record = version(&[
        (class("fc", 1, "old"), 1, 10, true),
        (class("fc", 1, "new"), 1, 20, true),
    ]);
    let node = |template: &'static [&'static str]| -> Seen {
        (NodeKind::Hardware, ("fc", 1), template, true)
    };
    // Two join, two old ones leave, and the two that joined are away for a while.
    let steps: Vec<_> = (0..6)
        .flat_map(|pair| {
            let (old, new) = (11_usize - 2 * pair, 2 * pair + 2);
            let left = old.saturating_sub(2);
            [(old, new), (left, new), (left, new - 2), (left, new)]
        })
        .collect();
    for (behind, rounds_a_step) in [(0, 1), (1, 1), (6, 1), (0, 5), (1, 5), (6, 5)] {
        let (mut stock, mut last, mut turns) = ([5_u64, 0], 0, Vec::new());
        for round in 0..(steps.len() + behind + 10) * rounds_a_step {
            let seen = (round / rounds_a_step).saturating_sub(behind * (round % 2));
            let (old, new) = steps[seen.min(steps.len() - 1)];
            let nodes = [alike(old, node(&["old"])), alike(new, node(&["new"]))].concat();
            let held =
                |startup: &internal::TemplateStartup| stock[usize::from(startup.built_at == 20)];
            let nodes = || cell(&nodes);
            let picked = pick_startup(&record, &shape(1), VirtRequirement::Any, nodes, held);
            let named = usize::from(picked.unwrap().0.built_at == 20);
            if named == last {
                stock[named] = (stock[named] + 2).min(5);
                stock[1 - named] = 0;
                if turns.last() != Some(&named) {
                    turns.push(named);
                }
            }
            last = named;
        }
        assert_eq!((turns, stock), (vec![0, 1], [0, 5]), "{behind} behind");
    }
}

/// A newer checkpoint of the class that is kept takes the place of the older one, stock or not.
#[test]
fn a_checkpoint_prepared_again_is_taken_though_there_is_stock_of_the_last() {
    let record = version(&[
        (class("fc", 1, "old"), 1, 10, true),
        (class("fc", 1, "old"), 1, 30, true),
        (class("fc", 1, "new"), 1, 20, true),
    ]);
    let nodes: Vec<Seen> = [&["old"], &["new"], &["new"]]
        .map(|template: &'static [&'static str; 1]| -> Seen {
            (NodeKind::Hardware, ("fc", 1), template, true)
        })
        .to_vec();
    let one_each = || cell(&nodes[..2]);
    let stock = |startup: &internal::TemplateStartup| u64::from(startup.built_at == 10);
    let picked = pick_startup(&record, &shape(1), VirtRequirement::Any, one_each, stock);
    assert_eq!(picked.unwrap().0.built_at, 30);
}

#[test]
fn a_version_whose_checkpoint_is_its_source_s_carries_its_memory() {
    let mut record = version(&[(class("fc", 1, "t2"), 1, 10, true)]);
    record.startups[0].producer = internal::TemplateStartupProducer::Start;
    assert!(!carries_source_memory(&record));
    record.startups[0].producer = internal::TemplateStartupProducer::Source;
    assert!(carries_source_memory(&record));
}

/// A build of 1 vCPU and `mem_mib` of `record`, on a node of `class` where one is named.
fn build(record: &internal::StoreTemplateRecord, mem_mib: u64, class: Option<Class>) -> BuildAsk {
    let room = Room {
        vcpus: 1,
        mem_mib,
        disk_mib: 1,
    };
    let allowed = Allowed {
        virt: VirtRequirement::Any,
        remote_memory: &[],
        rootfs: &[],
    };
    BuildAsk {
        room: room.request().unwrap(),
        constraints: boot_needs(record).unwrap().constraints(allowed).unwrap(),
        class,
    }
}

type Picked = std::result::Result<String, PublicCode>;

/// The node that builds, else the code of the refusal.
fn picked(
    record: &internal::StoreTemplateRecord,
    nodes: &[&crate::nodes::NodeEntry],
    facts: &NodeList,
    asked: &BuildAsk,
) -> Picked {
    match pick_build_node(record, nodes, facts, asked) {
        Ok((node, class)) => {
            assert_eq!(Some(class), Class::of(node));
            Ok(node.node_id.to_string())
        }
        Err(refused) => Err(refused.public_answer(OperationKind::Other).code),
    }
}

#[test]
fn with_no_facts_a_startup_build_runs_on_the_node_with_the_most_memory_of_a_class_it_may_take() {
    let none = NodeList::default();
    let record = version(&[(class("fc", 1, "t1"), 1, 1, true)]);
    let small = node("nodea", Some(("fc", 1)), &["t1"], 2048);
    let large = node("nodeb", Some(("fc", 1)), &["t2"], 8192);
    let classless = node("nodec", None, &["t1"], 65536);
    let of = |nodes: &[&crate::nodes::NodeEntry], mem_mib| {
        picked(&record, nodes, &none, &build(&record, mem_mib, None))
    };
    assert_eq!(of(&[&small, &large, &classless], 1024), Ok("nodeb".into()));
    assert_eq!(of(&[&small, &large], 4096), Ok("nodeb".into()));
    assert_eq!(of(&[&small], 4096), Err(PublicCode::CapacityUnavailable));
    assert_eq!(of(&[&classless], 1), Err(PublicCode::CapacityUnavailable));

    // A version of eight classes builds only on a node of one of them.
    let full: Vec<_> = (0..STARTUP_CLASSES_MAX)
        .map(|i| (class("fc", 1, &format!("t{i}")), 1, 1, true))
        .collect();
    let record = version(&full);
    let ninth = node("noded", Some(("fc", 1)), &["t9"], 8192);
    let asked = build(&record, 1, None);
    let pick = |nodes: &[&crate::nodes::NodeEntry]| picked(&record, nodes, &none, &asked);
    assert_eq!(pick(&[&small, &ninth]), Ok("nodea".into()), "t1 is held");
    assert_eq!(pick(&[&ninth]), Err(PublicCode::InvalidRequest));
}

#[test]
fn a_startup_build_runs_nearest_the_template_s_bytes_then_on_the_most_free_memory() {
    use agentrun_scheduling::HoldingFlags;

    let record = version(&[(class("fc", 1, "t1"), 1, 1, true)]);
    let key = record.artifact_id.clone();
    let realized = HoldingFlags {
        realized: true,
        ..HoldingFlags::default()
    };
    let registered = HoldingFlags::default();
    let a = node("nodea", Some(("fc", 1)), &["t1"], 65536);
    let b = node("nodeb", Some(("fc", 1)), &["t1"], 4096);
    let c = node("nodec", Some(("fc", 1)), &["t1"], 4096);
    let asked = build(&record, 1024, None);
    let pick = |view: &NodeList| picked(&record, &[&a, &b, &c], view, &asked);

    // The node that holds the template realized, though another has more free memory.
    let view = list([
        facts(&a, &["s3-main"], 8192, None),
        facts(&b, &["s3-main"], 2048, Some((&key, realized))),
        facts(&c, &["s3-main"], 4096, Some((&key, registered))),
    ]);
    assert_eq!(pick(&view), Ok("nodeb".into()));

    // At one distance, the most free memory; the table's sold memory counts for nothing.
    let view = list([
        facts(&a, &["s3-main"], 2048, Some((&key, registered))),
        facts(&b, &["s3-main"], 3072, Some((&key, registered))),
        facts(&c, &["s3-main"], 1024, None),
    ]);
    assert_eq!(pick(&view), Ok("nodeb".into()));

    // A node with too little free memory, one that does not read the origin, one that is not
    // placeable, and one the view does not show are not taken.
    let mut draining = (*facts(&a, &["s3-main"], 8192, Some((&key, realized)))).clone();
    draining.placeable = false;
    let view = list([
        Arc::new(draining),
        facts(&b, &["s3-other"], 8192, Some((&key, realized))),
        facts(&c, &["s3-main"], 512, Some((&key, realized))),
    ]);
    assert_eq!(pick(&view), Err(PublicCode::CapacityUnavailable));
    let view = list([facts(&c, &["s3-main"], 2048, None)]);
    assert_eq!(pick(&view), Ok("nodec".into()));

    // Another incarnation of a node is not the node of the table.
    let mut old = a.clone();
    old.instance = agentrun_identity::Uuid::now_v7();
    let view = list([facts(&old, &["s3-main"], 8192, Some((&key, realized)))]);
    assert_eq!(pick(&view), Err(PublicCode::CapacityUnavailable));
}

#[test]
fn a_build_goes_to_the_class_it_names_and_to_no_node_that_cannot_boot_the_version() {
    let record = version(&[]);
    let a = node("nodea", Some(("fc", 1)), &["t1"], 1);
    let b = node("nodeb", Some(("fc", 1)), &["t2", "t1"], 1);
    let entries = [&a, &b];
    let view = list([
        facts(&a, &["s3-main"], 200 << 10, None),
        facts(&b, &["s3-main"], 20 << 10, None),
    ]);
    let named = |revision, template: &str| {
        let class = Class::built_for(&class("fc", revision, template));
        picked(&record, &entries, &view, &build(&record, 1024, Some(class)))
    };
    // The class goes before free memory, and is the one a node saves as now: `nodeb` could run a
    // guest of t1 and builds for t2.
    assert_eq!(named(1, "t2"), Ok("nodeb".into()));
    assert_eq!(named(1, "t1"), Ok("nodea".into()));
    assert_eq!(named(2, "t2"), Err(PublicCode::LifecycleConflict));

    // A node of another VMM has more room, and does not boot the version.
    let another = |facts: &agentrun_scheduling::NodeSnapshot| {
        let mut traits = (*facts.traits).clone();
        traits.capabilities = vec!["backend.cloud-hypervisor".to_owned()];
        Arc::new(agentrun_scheduling::NodeSnapshot {
            traits: Arc::new(traits),
            ..facts.clone()
        })
    };
    let asked = build(&record, 1024, None);
    let large = another(&facts(&a, &["s3-main"], 200 << 10, None));
    let mixed = list([Arc::clone(&large), facts(&b, &["s3-main"], 20 << 10, None)]);
    assert_eq!(
        picked(&record, &entries, &mixed, &asked),
        Ok("nodeb".into())
    );
    let refused = pick_build_node(&record, &[&a], &list([large]), &asked).unwrap_err();
    assert_eq!(
        refused.public_answer(OperationKind::Other).code,
        PublicCode::LifecycleConflict,
        "it does not pass by waiting"
    );
    assert!(
        refused.to_string().contains("backend.firecracker"),
        "{refused}"
    );

    // Room is every resource the build takes.
    let mut busy = (*facts(&b, &["s3-main"], 20 << 10, None)).clone();
    busy.free = ResourceVector::of(&[(MEMORY, 20 << 30), (VCPU, 500)]).unwrap();
    let refused = picked(&record, &[&b], &list([Arc::new(busy)]), &asked);
    assert_eq!(refused, Err(PublicCode::CapacityUnavailable));
}

fn catalog(states: &[(&str, &str, internal::StoreToolkitState)]) -> Toolkits {
    Toolkits::from(internal::StoreToolkitCatalog {
        epoch: "e".to_owned(),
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

/// A take of stock mounts what the create's start names. The guest of a named snapshot has the
/// mounts it was captured with.
#[test]
fn a_take_mounts_the_toolkits_of_each_start_but_a_snapshot_s() {
    use internal::NodeStart;
    let mounts = Some(vec![internal::NodeToolkitMount {
        path: "/opt/a".to_owned(),
        ..internal::NodeToolkitMount::default()
    }]);
    let path = Some("/opt/out".to_owned());
    macro_rules! mounting {
        ($kind:ident) => {
            NodeStart::$kind(internal::$kind {
                toolkit_mounts: mounts.clone(),
                export_path: path.clone(),
                ..Default::default()
            })
        };
    }
    for start in [
        mounting!(NodeBootConfigured),
        mounting!(NodeBootRegistered),
        mounting!(NodeRestoreStartupLocal),
        mounting!(NodeRestoreStartupRegistered),
    ] {
        assert_eq!(toolkits_of(&start), (mounts.clone(), path.clone()));
    }
    for start in [
        NodeStart::NodeRestoreSnapshotConfigured(Default::default()),
        NodeStart::NodeRestoreSnapshotRegistered(Default::default()),
    ] {
        assert_eq!(toolkits_of(&start), (None, None));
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
            disk_versions: None,
        }),
        vcpus: 1,
        mem_mib: 512,
        disk_mib: 1_024,
        scratch_mib: 0,
        served_from: public::ServedFrom::Template,
        needs: Needs::default(),
        template: None,
    }
}

#[test]
fn an_ask_for_idle_caches_is_whole_or_absent_and_of_a_guest_that_has_them() {
    let ask = |after_secs, min_growth_mib| public::SandboxIdleReclaimRequest {
        after_secs,
        min_growth_mib,
        max_cpu_millicores: None,
    };
    assert_eq!(idle_reclaim_of(None).unwrap(), None);
    // Off is absent, whatever the other figures are.
    assert_eq!(idle_reclaim_of(Some(&ask(0, Some(0)))).unwrap(), None);
    let asked = idle_reclaim_of(Some(&ask(60, None))).unwrap().unwrap();
    assert_eq!(asked.after_secs, 60);
    assert_eq!(asked.min_growth_mib, Some(32));
    assert_eq!(asked.max_cpu_millicores, Some(50));
    let error = idle_reclaim_of(Some(&ask(60, Some(0)))).unwrap_err();
    assert_eq!(
        error.public_code(OperationKind::Create),
        PublicCode::InvalidRequest
    );
    check_guest_rests(None).unwrap();
    let mut runtime = internal::TemplateRuntime::default();
    for (os, rests) in [
        (internal::template_platform::Os::Linux, true),
        (internal::template_platform::Os::Android, true),
        (internal::template_platform::Os::Windows, false),
        (internal::template_platform::Os::Macos, false),
    ] {
        runtime.platform.os = os;
        let checked = check_guest_rests(Some(&runtime));
        assert_eq!(checked.is_ok(), rests, "{os:?}");
        if let Err(error) = checked {
            assert_eq!(
                error.public_code(OperationKind::Create),
                PublicCode::UnsupportedCombination
            );
        }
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
    // 64 MiB of scratch disk take a whole GiB of the node, beside the root.
    assert_eq!(start.scratch_mib, 1_024);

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
fn every_kind_of_start_carries_its_mounts_and_their_policy() {
    use internal::NodeStart::{
        NodeBootConfigured, NodeBootRegistered, NodeRestoreSnapshotConfigured,
        NodeRestoreSnapshotRegistered, NodeRestoreStartupLocal, NodeRestoreStartupRegistered,
    };
    let volume = serde_json::json!({
        "name": "vol",
        "guest_path": "/vol",
        "source": {"kind": "provider", "provider": "fs", "volume": "v1", "access": "exclusive"},
        "snapshot_policy": "excluded"
    });
    let request = create_with(serde_json::json!([volume.clone()]), true);
    for of in [
        NodeBootConfigured(internal::NodeBootConfigured::default()),
        NodeBootRegistered(internal::NodeBootRegistered::default()),
        NodeRestoreStartupLocal(internal::NodeRestoreStartupLocal::default()),
        NodeRestoreStartupRegistered(internal::NodeRestoreStartupRegistered::default()),
        NodeRestoreSnapshotConfigured(internal::NodeRestoreSnapshotConfigured::default()),
        NodeRestoreSnapshotRegistered(internal::NodeRestoreSnapshotRegistered::default()),
    ] {
        let mut start = configured_boot();
        start.start = of;
        bind_mounts(&mut start, &request).unwrap();
        let sent = serde_json::to_value(&start.start).unwrap();
        let kind = &sent["kind"];
        assert_eq!(
            sent["mounts"],
            serde_json::json!([volume.clone()]),
            "{kind}"
        );
        assert_eq!(sent["live_fs"]["capture"], "detach_on_pause", "{kind}");
        assert_eq!(start.needs.mounts.len(), 1, "{kind}");
    }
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

    // The node finds a mount by its name.
    let other = serde_json::json!({"guest_path": "/other"});
    let twice = serde_json::json!([
        volume("read_only", serde_json::json!({})),
        volume("read_only", other)
    ]);
    refused(&create_with(twice, true), "mounts[1].name");

    // The hold budget is 1 ms to 600 s, of a create whose pauses keep the mounts.
    let mut request = create_with(
        serde_json::json!([volume("exclusive", serde_json::json!({}))]),
        true,
    );
    request.live_fs.as_mut().unwrap().hold_budget_ms = Some(600_001);
    refused(&request, "hold_budget_ms");
    request.live_fs.as_mut().unwrap().hold_budget_ms = Some(600_000);
    refused(&request, "remount_on_resume");
    request.live_fs.as_mut().unwrap().capture = public::LiveFsCapture::RemountOnResume;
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

/// A rate of `bytes` and `operations`, or of one of them.
fn token_rate(bytes: Option<u64>, operations: Option<u64>) -> internal::TokenRate {
    internal::TokenRate {
        bytes_per_sec: bytes,
        operations_per_sec: operations,
        burst_secs: 30,
    }
}

#[test]
fn a_resize_moves_a_rate_of_the_class_and_only_lowers_one_of_the_sandbox() {
    let resized = |now: &Option<_>, was: &Option<_>, will: &Option<_>| {
        super::resized_rate(now.as_ref(), was.as_ref(), will.as_ref())
    };
    let class = |vcpus: u64| Some(token_rate(Some(50 * vcpus), Some(1_000 * vcpus)));
    assert_eq!(resized(&class(2), &class(2), &class(4)), class(4));
    // Its own rate of bytes beside the class's rate of operations.
    let own = Some(token_rate(Some(120), Some(4_000)));
    let larger = Some(token_rate(Some(120), Some(8_000)));
    assert_eq!(resized(&own, &class(4), &class(8)), larger);
    assert_eq!(resized(&own, &class(4), &class(1)), class(1));
    // A class that sets no ceiling gives none, and takes none away.
    assert_eq!(resized(&None, &None, &None), None);
    assert_eq!(resized(&own, &None, &None), own);
}

/// Refused before anything is placed: the node would refuse it too, and at the expiry nobody is
/// there to answer.
#[test]
fn a_lifecycle_whose_captures_the_live_mounts_forbid_is_refused() {
    let request = |capture: &str, lifecycle: serde_json::Value| {
        let volume = serde_json::json!([{
            "name": "vol",
            "guest_path": "/vol",
            "source": {"kind": "provider", "provider": "fs", "volume": "v1", "access": "exclusive"},
            "snapshot_policy": "excluded"
        }]);
        let mut request = serde_json::to_value(create_with(volume, true)).unwrap();
        request["live_fs"]["capture"] = capture.into();
        request["lifecycle"] = lifecycle;
        serde_json::from_value::<public::CreateSandboxRequest>(request).unwrap()
    };
    let refusal = |request: &public::CreateSandboxRequest, replicas| {
        let error = check_captures(request, replicas).err()?;
        assert!(
            matches!(
                &error,
                ApiError::Refused { answer, .. } if answer.code == PublicCode::NotCapturable
            ),
            "{error}"
        );
        Some(error.to_string())
    };
    let pauses = serde_json::json!({"on_expiry": "pause"});
    let idles = serde_json::json!({"idle_timeout_secs": 60});
    let neither = serde_json::json!({"on_expiry": "kill", "idle_timeout_secs": 0});
    for asked in [&pauses, &idles] {
        for (capture, why) in [
            ("no_capture", "live_fs_no_capture"),
            ("detach_on_pause", "live_fs_unattended"),
        ] {
            let told = refusal(&request(capture, asked.clone()), None).unwrap();
            assert!(told.contains(why), "{told}");
        }
        assert_eq!(
            refusal(&request("remount_on_resume", asked.clone()), None),
            None
        );
    }
    assert_eq!(
        refusal(&request("detach_on_pause", neither.clone()), None),
        None
    );
    let replicated = refusal(&request("remount_on_resume", neither), Some(60)).unwrap();
    assert!(replicated.contains("replication"), "{replicated}");
    let mut plain = request("detach_on_pause", pauses);
    plain.live_fs = None;
    plain.mounts = None;
    assert_eq!(refusal(&plain, Some(60)), None);
}

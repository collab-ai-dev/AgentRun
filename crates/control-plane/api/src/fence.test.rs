use agentrun_identity::{NodeTag, Uuid};
use proptest::prelude::*;

use super::*;
use crate::testkit::{TENANT, node_record, record};

fn instance() -> Uuid {
    Uuid::from_bytes([3; 16])
}

fn node() -> NodeEntry {
    let record = node_record("nodea", instance(), "node0001", "https://nodea.test");
    NodeEntry::of_record(&record).unwrap()
}

fn asked(node: &NodeEntry, born: Born) -> Asked<'_> {
    Asked {
        tenant: TenantId::parse(TENANT).unwrap(),
        operation: OperationId::from_uuid(Uuid::from_bytes([9; 16])),
        born,
        node,
    }
}

#[test]
fn an_attempt_owns_the_one_id_it_derives() {
    let node = node();
    let asked = asked(&node, Born::Attempt);
    let derived = asked.derived();
    assert_eq!(own(&asked, derived), Ok(()));
    let older = SandboxId::new(asked.tenant, 5, node.tag);
    assert_eq!(own(&asked, older), Err("operation"));
    let build = Asked {
        born: Born::Build,
        ..asked
    };
    assert_eq!(own(&build, derived), Ok(()));
    assert_eq!(own(&build, older), Err("operation"));
}

#[test]
fn stock_is_the_caller_s_and_of_the_node_that_hands_it_over() {
    let node = node();
    let asked = asked(&node, Born::Stock);
    let other_tenant = TenantId::parse("tenant02").unwrap();
    let other_tag = NodeTag::parse("node0002").unwrap();
    assert_eq!(
        own(&asked, SandboxId::new(asked.tenant, 5, node.tag)),
        Ok(())
    );
    assert_eq!(
        own(&asked, SandboxId::new(other_tenant, 5, node.tag)),
        Err("tenant")
    );
    assert_eq!(
        own(&asked, SandboxId::new(asked.tenant, 5, other_tag)),
        Err("tag")
    );
}

#[test]
fn a_record_is_fit_only_new_born_running_and_taken() {
    type Change = fn(&mut internal::NodeSandboxRecord);
    let node = node();
    let asked = asked(&node, Born::Attempt);
    let sandbox = asked.derived();
    let good = record(&sandbox.to_string(), "nodea", instance());
    assert_eq!(fit(&asked, sandbox, &good), Ok(()));
    let changes: [(&str, Change); 10] = [
        ("sandbox_id", |r| r.sandbox_id = "s".to_owned()),
        ("tenant_id", |r| r.tenant_id = "tenant02".to_owned()),
        ("owner", |r| r.owner.node_id = "nodeb".to_owned()),
        ("owner", |r| {
            r.owner.instance_uid = Uuid::from_bytes([4; 16])
        }),
        ("state", |r| {
            r.state = internal::NodeSandboxLifecycle::PausedLocalReady;
        }),
        ("tenancy", |r| r.tenancy = "1".to_owned()),
        ("tenancy", |r| r.tenancy = "x".to_owned()),
        ("seq", |r| r.seq = "0".to_owned()),
        ("execution_id", |r| r.execution_id = None),
        ("warm_key", |r| r.warm_key = Some("k".to_owned())),
    ];
    for (field, change) in changes {
        let mut record = good.clone();
        change(&mut record);
        assert_eq!(fit(&asked, sandbox, &record), Err(field));
    }
}

proptest! {
    /// Whatever ID a node names, only one of the caller's tenant and the node's own tag passes,
    /// and of those an attempt accepts the one it derived.
    #[test]
    fn no_id_a_node_makes_up_passes(tenant in 0u8..3, id: u128, tag in 0u8..3, stock: bool) {
        let node = node();
        let born = if stock { Born::Stock } else { Born::Attempt };
        let asked = asked(&node, born);
        let tenant = TenantId::parse(&format!("tenant0{tenant}")).unwrap();
        let tag = NodeTag::parse(&format!("node000{tag}")).unwrap();
        let sandbox = SandboxId::new(tenant, id, tag);
        let passed = own(&asked, sandbox).is_ok();
        let its_own = tenant == asked.tenant && tag == node.tag;
        prop_assert_eq!(passed, its_own && (stock || sandbox == asked.derived()));
    }
}

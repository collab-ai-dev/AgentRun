use agentrun_error::ErrorExt;
use agentrun_internal_api::models::NodeRegistrySnapshot;

use super::*;
use crate::registry::ReadStart;
use crate::testkit::node_record;

fn registration(control: &str, data: &str, fact: Option<&str>) -> NodeRegistrationRequest {
    NodeRegistrationRequest {
        control_address: control.to_owned(),
        data_plane_address: data.to_owned(),
        fact_address: fact.map(str::to_owned),
        ..NodeRegistrationRequest::default()
    }
}

fn addresses(require_tls: bool) -> NodeAddresses {
    NodeAddresses {
        rule: Arc::new(AddressRule {
            require_tls,
            ..AddressRule::default()
        }),
        names: false,
    }
}

fn code(refused: Result<()>) -> PublicCode {
    let status = refused.unwrap_err().status_code();
    status
        .public_answer(agentrun_error::OperationKind::Other)
        .unwrap()
        .code
}

#[test]
fn a_registration_states_addresses_that_a_node_of_the_cell_has() {
    let rule = addresses(true);
    let good = "https://10.0.0.5:2672";
    rule.check(&registration(good, "", Some("10.0.0.5:2674")))
        .unwrap();
    rule.check(&registration("node-a.cell:2672", good, None))
        .unwrap();
    for away in [
        registration("http://10.0.0.5:7000", "", None),
        registration(good, "http://10.0.0.5:7000", None),
        registration("https://169.254.169.254", "", None),
        registration(good, "", Some("127.0.0.1:2674")),
    ] {
        assert_eq!(code(rule.check(&away)), PublicCode::Forbidden, "{away:?}");
    }
    for malformed in [
        registration("https://user:pw@h:1/x?y", "", None),
        registration(good, "https://h:1/x", None),
        registration(good, "", Some("a b")),
        registration("", "", None),
    ] {
        assert_eq!(
            code(rule.check(&malformed)),
            PublicCode::InvalidRequest,
            "{malformed:?}"
        );
    }
    let cleartext = registration("http://10.0.0.5:7000", "", None);
    addresses(false).check(&cleartext).unwrap();
}

#[test]
fn a_node_is_asked_for_its_name_and_the_store_for_nothing() {
    let nodes = Arc::new(NodeTable::new());
    let instance = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1));
    let mut admissions = crate::nodes::NodeAdmissions::new();
    let id = agentrun_identity::NodeId::parse("nodea").unwrap();
    admissions.admit(id, instance, Arc::from("control-token-a-0123456789"));
    nodes.set_admissions(Arc::new(admissions));
    let mut record = node_record("nodea", instance, "node0001", "https://Node-A.cell:2672/");
    record.fact_address = Some("node-a.cell:2674".to_owned());
    let snapshot = NodeRegistrySnapshot {
        epoch: "e".to_owned(),
        revision: 1,
        nodes: vec![record],
    };
    let read = ReadStart {
        monotonic_ns: None,
        unix_ms: 1,
    };
    nodes.install(snapshot, read);
    let guard = |names| {
        let addresses = NodeAddresses {
            names,
            ..addresses(true)
        };
        NodeGuard::new(addresses, "https://store.cell:2671", Arc::clone(&nodes))
    };
    let demand = |guard: &NodeGuard, uri: &str| guard.demand(&uri.parse().unwrap());
    let asks = guard(true);
    for hers in [
        "https://node-a.cell:2672/internal/v1/sandboxes",
        "https://node-a.cell:2674/agentrun.fact.Facts/Watch",
    ] {
        let asked = demand(&asks, hers).unwrap();
        assert_eq!(asked.name.as_deref(), Some("agentrun-node:nodea"), "{hers}");
    }
    assert!(demand(&asks, "https://store.cell:2671/internal/v1/anchors/x").is_none());
    // Where no node is, no certificate is good.
    let nowhere = demand(&asks, "https://node-b.cell:2672/").unwrap();
    assert_eq!(nowhere.name.as_deref(), Some("agentrun-node:"));
    let unnamed = demand(&guard(false), "https://node-a.cell:2672/").unwrap();
    assert_eq!(unnamed.name, None);
}

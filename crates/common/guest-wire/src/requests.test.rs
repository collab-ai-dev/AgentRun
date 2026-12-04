use super::*;
use crate::operations::{ReclaimGuestRequest, ThawGuestRequest};

#[test]
fn the_table_names_every_operation_of_the_schema_once_in_its_order() {
    let names: Vec<&str> = OPERATIONS.iter().map(|rules| rules.name).collect();
    assert_eq!(names, AgentRequest::OPERATIONS);
}

#[test]
fn the_classes_follow_the_wire() {
    let class = |name| rules_of(name).unwrap().class;
    assert_eq!(class("session_input"), RequestClass::Reader);
    assert_eq!(class("resize_pty"), RequestClass::Reader);
    assert_eq!(class("close_session"), RequestClass::Control);
    assert_eq!(class("thaw_guest"), RequestClass::Recovery);
    assert_eq!(class("execute"), RequestClass::Ordinary);
    for rules in &OPERATIONS {
        if rules.class == RequestClass::Lifecycle {
            assert!(!rules.remembered, "{} is a lifecycle request", rules.name);
        }
        if rules.uncertain {
            assert!(
                rules.remembered,
                "{} is uncertain and forgotten",
                rules.name
            );
        }
    }
    for remembered in ["execute", "create_session", "set_hooks", "commit_workspace"] {
        assert!(rules_of(remembered).unwrap().remembered, "{remembered}");
    }
    assert!(rules_of("reboot").is_none());
    assert_eq!(RequestClass::Lifecycle.as_str(), "lifecycle");
}

#[test]
fn a_request_answers_its_rules() {
    let thaw = AgentRequest::ThawGuest(ThawGuestRequest { generation: 1 });
    assert_eq!(thaw.class(), RequestClass::Recovery);
    assert!(!thaw.remembered());
    assert_eq!(thaw.rules().name, "thaw_guest");
    assert_eq!(AgentRequest::Probe.class(), RequestClass::Ordinary);
}

#[test]
fn a_reclaim_stop_needs_wire_1_3() {
    let reclaim = |steps: Vec<ReclaimStep>| {
        AgentRequest::ReclaimGuest(ReclaimGuestRequest {
            generation: 1,
            steps,
            step_budget_ms: 100,
            trim_round: None,
        })
    };
    assert_eq!(
        reclaim(vec![ReclaimStep::Sync]).required_wire(),
        GuestWireVersion { major: 1, minor: 0 }
    );
    assert_eq!(
        reclaim(vec![ReclaimStep::Sync, ReclaimStep::StopReclaim]).required_wire(),
        GuestWireVersion { major: 1, minor: 3 }
    );
    assert_eq!(
        AgentRequest::Probe.required_wire(),
        GuestWireVersion { major: 1, minor: 0 }
    );
}

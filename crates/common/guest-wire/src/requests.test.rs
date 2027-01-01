use super::*;
use crate::operations::{
    MountNfsRequest, NfsCacheLookups, NfsMount, ReclaimGuestRequest, ThawGuestRequest,
};

#[test]
fn the_table_names_every_operation_of_the_schema_once_in_its_order() {
    let names: Vec<&str> = OPERATIONS.iter().map(|rules| rules.name).collect();
    assert_eq!(names, AgentRequest::OPERATIONS);
}

#[test]
fn the_classes_follow_the_wire() {
    let class = |name| rules_of(name).unwrap().class;
    assert_eq!(class("resize_pty"), RequestClass::Reader);
    assert_eq!(class("close_session"), RequestClass::Control);
    assert_eq!(class("thaw_guest"), RequestClass::Recovery);
    assert_eq!(class("execute"), RequestClass::Ordinary);
    assert_eq!(class("run_hook"), RequestClass::Hook);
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
    assert_eq!(RequestClass::WriteBack.as_str(), "write_back");
    assert_eq!(RequestClass::Hook.as_str(), "hook");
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

#[test]
fn a_cached_mount_s_bounds_and_replaced_servers_need_wire_1_4() {
    let mount = |cache_secs: Option<u32>, cache_lookups: Option<NfsCacheLookups>| NfsMount {
        name: "vol0".to_owned(),
        guest_path: "/mnt/vol0".to_owned(),
        server: "10.0.0.1".to_owned(),
        port: 2049,
        read_only: true,
        cache: true,
        cache_secs,
        cache_lookups,
    };
    let request = |mounts: Vec<NfsMount>| {
        AgentRequest::MountNfs(MountNfsRequest {
            generation: 1,
            servers_replaced: None,
            mounts,
        })
    };
    // A mount that names no bound is mounted by an agent that knows none.
    assert_eq!(
        request(vec![mount(None, None)]).required_wire(),
        GuestWireVersion { major: 1, minor: 0 }
    );
    let four = GuestWireVersion { major: 1, minor: 4 };
    assert_eq!(
        request(vec![mount(None, None), mount(Some(10), None)]).required_wire(),
        four
    );
    assert_eq!(
        request(vec![mount(None, Some(NfsCacheLookups::Positive))]).required_wire(),
        four
    );
    // A guest that does not know that its servers were replaced would keep its old mounts.
    let replaced = AgentRequest::MountNfs(MountNfsRequest {
        generation: 1,
        servers_replaced: Some(true),
        mounts: vec![mount(None, None)],
    });
    assert_eq!(replaced.required_wire(), four);
    // The write-back of a disk came with the minor after it.
    let five = GuestWireVersion { major: 1, minor: 5 };
    let write_back = AgentRequest::WriteBackBlock(crate::operations::WriteBackBlockRequest {
        name: Some("work".into()),
    });
    assert_eq!(write_back.required_wire(), five);
    assert_eq!(write_back.class(), RequestClass::WriteBack);
    assert!(!write_back.remembered());
    assert!(four.require(five, "write_back_block").is_err());
    // The same request without a name writes the root back, and needs the minor after it.
    let six = GuestWireVersion { major: 1, minor: 6 };
    let root = AgentRequest::WriteBackBlock(crate::operations::WriteBackBlockRequest::default());
    assert_eq!(root.required_wire(), six);
    assert!(five.require(six, "write_back_block").is_err());
    assert!(six < GuestWireVersion::CURRENT);
    assert!(
        GuestWireVersion { major: 1, minor: 3 }
            .require(four, "mount_nfs")
            .is_err()
    );
}

#[test]
fn a_window_and_an_exit_alone_need_the_wire_that_has_them() {
    let wire = |operation: &str, payload: serde_json::Value| {
        let request = serde_json::json!({"operation": operation, "payload": payload});
        serde_json::from_value::<AgentRequest>(request)
            .unwrap()
            .required_wire()
    };
    let first = GuestWireVersion { major: 1, minor: 0 };
    for (operation, plain, more) in [
        (
            "execute",
            serde_json::json!({"argv": ["x"]}),
            "output_window",
        ),
        (
            "create_session",
            serde_json::json!({"argv": ["x"], "kind": "pty"}),
            "output_window",
        ),
        (
            "attach",
            serde_json::json!({"kind": "execution", "id": 1}),
            "output_window",
        ),
    ] {
        assert_eq!(wire(operation, plain.clone()), first, "{operation}");
        let mut asks = plain;
        asks[more] = 1.into();
        assert_eq!(
            wire(operation, asks),
            GuestWireVersion::PROCESS_CREDIT,
            "{operation}"
        );
    }
    assert_eq!(
        wire(
            "attach",
            serde_json::json!({"kind": "execution", "id": 1, "exit_only": true})
        ),
        GuestWireVersion::PROCESS_CREDIT
    );
}

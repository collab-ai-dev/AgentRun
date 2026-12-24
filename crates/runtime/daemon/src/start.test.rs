#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::net::UnixDatagram;
use std::time::Duration;

use agentrun_node_config::Choice;

use super::{LANDLOCK, Progress, Step, not_composed, position, refuse_unrestricted, step};
use crate::systemd::{Manager, Notifier, NotifyAddress};

const ORDER: &[Step] = &[step("first"), not_composed("second"), step("third")];

#[test]
fn a_walk_tells_the_service_manager_each_step_it_enters() {
    let dir = tempfile::Builder::new()
        .prefix("st")
        .tempdir_in("/tmp")
        .unwrap();
    let path = dir.path().join("notify");
    let socket = UnixDatagram::bind(&path).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let manager = Manager::with(Some(Notifier::new(NotifyAddress::Path(path))), None);
    let mut progress = Progress::new("test", ORDER, &manager);
    progress.enter("first");
    let mut buffer = [0u8; 256];
    let n = socket.recv(&mut buffer).unwrap();
    assert_eq!(&buffer[..n], b"STATUS=test 1/3: first");
    progress.enter("third");
    let n = socket.recv(&mut buffer).unwrap();
    assert_eq!(&buffer[..n], b"STATUS=test 3/3: third");
    assert_eq!(progress.current(), "third");
    // A step behind the walk is out of order and changes nothing.
    progress.enter("first");
    assert_eq!(progress.current(), "third");
}

fn check(order: &[Step], ready: &str) {
    for (index, step) in order.iter().enumerate() {
        assert_eq!(
            position(order, step.does),
            Some(index),
            "{:?} is named twice",
            step.does
        );
    }
    let ready = position(order, ready).expect("the order names its readiness");
    assert!(order[ready].composed);
    assert!(
        order
            .last()
            .is_some_and(|last| last.does.starts_with("stop"))
    );
}

#[test]
fn every_process_s_order_names_each_step_once_and_ends_with_its_stop() {
    check(
        crate::control::START_ORDER,
        "bind the control listener and send READY=1",
    );
    check(
        crate::remote::START_ORDER,
        "bind the channel socket or take the kept one; send READY=1",
    );
    check(crate::net::START_ORDER, "send READY=1");
    check(crate::egress::START_ORDER, "send READY=1");
}

/// The steps a process's source enters, in the order it names them.
fn entered(source: &'static str) -> Vec<&'static str> {
    source
        .split("progress.enter(\"")
        .skip(1)
        .filter_map(|rest| rest.split_once("\")").map(|(does, _)| does))
        .collect()
}

#[test]
fn a_process_that_must_be_restricted_and_cannot_be_does_not_start() {
    for process in ["network process", "remote process", "egress workers"] {
        let refused = refuse_unrestricted(process, Choice::On).unwrap_err();
        assert!(refused.to_string().contains(process), "{refused}");
        for choice in [Choice::Auto, Choice::Off] {
            refuse_unrestricted(process, choice).unwrap();
        }
    }
    // Each of them says in its order that it is not held.
    for order in [
        crate::net::START_ORDER,
        crate::egress::START_ORDER,
        crate::remote::START_ORDER,
    ] {
        let step = order[position(order, LANDLOCK).unwrap()];
        assert!(step.restricts && !step.composed);
    }
}

#[test]
fn every_step_a_process_enters_is_a_step_of_its_order() {
    // A step outside the order is entered as a warning at every start, and its status never
    // reaches the service manager.
    for (process, source, order) in [
        (
            "control",
            include_str!("control.rs"),
            crate::control::START_ORDER,
        ),
        (
            "remote",
            include_str!("remote.rs"),
            crate::remote::START_ORDER,
        ),
        ("net", include_str!("net.rs"), crate::net::START_ORDER),
        (
            "egress",
            include_str!("egress.rs"),
            crate::egress::START_ORDER,
        ),
    ] {
        let entered = entered(source);
        assert!(!entered.is_empty(), "{process} enters no step");
        let mut at = 0;
        for does in entered {
            let Some(index) = order.iter().position(|step| step.does == does) else {
                panic!("{process} enters \"{does}\", which its order does not name");
            };
            assert!(
                index >= at,
                "{process} enters \"{does}\" behind a later step of its order"
            );
            at = index;
        }
    }
}

#[test]
fn the_control_process_takes_inventory_after_it_serves_and_probes_before_its_driver() {
    let order = crate::control::START_ORDER;
    let at = |does| position(order, does).unwrap();
    assert!(
        at("create the directories and open the node store") < at("probe the host capabilities")
    );
    assert!(at("probe the host capabilities") < at("prepare the VMM driver"));
    assert!(at("prepare the VMM driver") < at("build the engine and the mount plane"));
    assert!(at("bind the control listener and send READY=1") < at("take inventory"));
    assert!(at("take inventory") < at("start the background loops"));
    // A networked create finds an egress worker group from the moment the node is ready.
    assert!(
        at("build the engine and the mount plane") < at("prepare the first egress worker group")
    );
    assert!(
        at("prepare the first egress worker group")
            < at("bind the control listener and send READY=1")
    );
    assert_eq!(order.len(), 28);
}

#[test]
fn the_remote_process_is_ready_once_its_socket_is_bound_before_it_reopens_backings() {
    let order = crate::remote::START_ORDER;
    let at = |does| position(order, does).unwrap();
    assert!(at("lock the remote lock") < at("build the serving and background runtimes"));
    assert!(
        at("bind the channel socket or take the kept one; send READY=1")
            < at("reopen every backing an earlier process left")
    );
}

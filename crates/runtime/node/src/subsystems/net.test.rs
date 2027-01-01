#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_node_channel::net::v1 as wire;
use agentrun_node_channel::{ContractVersion, encode_frame, frame_length};
use agentrun_node_store::{NodeState, RowObserver};
use prost::Message;

use super::{KeptLink, NetConnection, NetPlane};
use crate::subsystems::{NetworkPlane, SessionActivity};
use crate::testing::{FakeNode, mutation};

fn routes(sent: &[wire::ToNet]) -> Vec<wire::to_net::Message> {
    sent.iter()
        .filter_map(|message| message.message.clone())
        .collect()
}

fn last_route(sent: &[wire::ToNet]) -> wire::Route {
    routes(sent)
        .into_iter()
        .rev()
        .find_map(|message| match message {
            wire::to_net::Message::Route(change) => change.route,
            _ => None,
        })
        .unwrap()
}

#[test]
fn routes_follow_each_row_as_it_commits() {
    let node = FakeNode::new();
    let link = Arc::new(KeptLink::default());
    let plane = Arc::new(NetPlane::new(node.dir.path(), Arc::clone(&link) as _));
    node.engine()
        .store()
        .observe(Arc::clone(&plane) as Arc<dyn RowObserver>);
    let engine = node.engine();

    // A create is routed `creating`, then `running` with its VMM's socket and run.
    let id = node.create();
    let sent = link.take();
    let route = last_route(&sent);
    assert_eq!(route.sandbox_id, id.to_string());
    assert_eq!(route.state, wire::Lifecycle::Running as i32);
    assert!(route.vsock.is_some());
    assert_eq!(route.execution_id.len(), 16);
    assert_eq!(route.auto_resume, Some(true));
    assert_eq!(route.data_plane, wire::DataPlane::Open as i32);
    assert!(routes(&sent).iter().any(|message| matches!(
        message,
        wire::to_net::Message::Route(wire::RouteChange { route: Some(route) })
            if route.state == wire::Lifecycle::Creating as i32
    )));

    // A capture holds the data plane; a pause routes `paused` with its resume mode.
    plane.close_egress(id).unwrap();
    assert_eq!(
        last_route(&link.take()).data_plane,
        wire::DataPlane::Held as i32
    );
    plane.open_egress(id).unwrap();
    link.take();
    engine
        .pause(
            id,
            crate::PauseRequest {
                mutation: mutation(),
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: false,
            },
        )
        .unwrap();
    let paused = last_route(&link.take());
    assert_eq!(paused.state, wire::Lifecycle::PausedLocalReady as i32);
    assert_eq!(
        paused.resume_mode,
        Some(wire::ResumeMode::MemoryRestore as i32)
    );
    assert!(paused.vsock.is_none());

    // A kill unroutes it; the state names nothing of it.
    engine.kill(id, mutation()).unwrap();
    assert!(routes(&link.take()).iter().any(|message| matches!(
        message,
        wire::to_net::Message::Unroute(unroute) if unroute.sandbox_id == id.to_string()
    )));
    let Some(wire::to_net::Message::State(state)) = plane.state().message else {
        panic!("a state");
    };
    assert!(state.routes.is_empty());
}

#[test]
fn warm_stock_is_routed_as_creating() {
    let node = FakeNode::new();
    let link = Arc::new(KeptLink::default());
    let plane = Arc::new(NetPlane::new(node.dir.path(), Arc::clone(&link) as _));
    node.engine()
        .store()
        .observe(Arc::clone(&plane) as Arc<dyn RowObserver>);
    let id = crate::testing::sandbox();
    node.engine()
        .build_warm(crate::entry::warm::warm_request(
            node.boot_request(id),
            "boot:x",
        ))
        .unwrap();
    let route = last_route(&link.take());
    assert_eq!(route.state, wire::Lifecycle::Creating as i32);
    assert!(route.vsock.is_some());
}

/// A network process: reads `count` frames, then sends `send`, then reads until the end.
fn network_process(
    listener: UnixListener,
    send: Vec<wire::FromNet>,
) -> std::thread::JoinHandle<Vec<wire::ToNet>> {
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut got = Vec::new();
        let read = |stream: &mut std::os::unix::net::UnixStream| -> Option<wire::ToNet> {
            let mut header = [0u8; 4];
            stream.read_exact(&mut header).ok()?;
            let mut body = vec![0u8; frame_length(header).ok()?];
            stream.read_exact(&mut body).ok()?;
            wire::ToNet::decode(body.as_slice()).ok()
        };
        got.push(read(&mut stream).unwrap());
        for message in send {
            stream.write_all(&encode_frame(&message).unwrap()).unwrap();
        }
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        while let Some(message) = read(&mut stream) {
            got.push(message);
        }
        got
    })
}

fn from_net(message: wire::from_net::Message) -> wire::FromNet {
    wire::FromNet {
        version: Some(ContractVersion::NET.into()),
        message: Some(message),
    }
}

#[test]
fn a_connection_states_everything_first_takes_beats_and_answers_resume_asks() {
    let node = FakeNode::new();
    let id = node.create();
    let plane = Arc::new(NetPlane::new(
        node.dir.path(),
        Arc::new(KeptLink::default()) as _,
    ));
    plane.seed(&node.engine().store().live_rows());
    let dir = tempfile::Builder::new().prefix("nc").tempdir().unwrap();
    let socket = dir.path().join("net.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let process = network_process(
        listener,
        vec![
            from_net(wire::from_net::Message::Beat(wire::Beat {
                status: None,
                activity: vec![wire::Activity {
                    sandbox_id: id.to_string(),
                    idle: Some(wire::activity::Idle::Busy(wire::Busy {})),
                }],
            })),
            from_net(wire::from_net::Message::Resume(wire::Resume {
                ask: 9,
                sandbox_id: id.to_string(),
                paused_tenancy: 0,
                paused_execution_id: Vec::new(),
            })),
        ],
    );
    let connection = NetConnection::connect(
        &socket,
        &plane,
        Arc::new(|ask: wire::Resume, reply: crate::subsystems::ResumeReply| {
            reply.send(wire::resumed::Outcome::Refused(wire::ResumeRefused {
                reason: format!("{} runs", ask.sandbox_id),
                retry_after_ms: None,
                explicit_resume_required: false,
            }));
        }),
        None,
    )
    .unwrap();
    let until = Instant::now() + Duration::from_secs(5);
    while !plane.has_open_session(id) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(plane.has_open_session(id), "the beat reached the plane");
    assert!(connection.served());
    assert_eq!(connection.refusal(), None);
    std::thread::sleep(Duration::from_millis(100));
    drop(connection);
    plane.relink(Arc::new(KeptLink::default()));
    let got = process.join().unwrap();
    let Some(wire::to_net::Message::State(state)) = &got[0].message else {
        panic!("the state comes first, not {:?}", got[0]);
    };
    assert_eq!(state.routes.len(), 1);
    assert!(got.iter().any(|message| matches!(
        &message.message,
        Some(wire::to_net::Message::Resumed(resumed)) if resumed.ask == 9
    )));
}

/// What is stated first has every guest's credential.
#[cfg(target_os = "linux")] // The user behind a socket is asked of Linux alone.
#[test]
fn a_socket_that_another_user_serves_is_told_nothing() {
    let own = rustix::process::getuid().as_raw();
    let dir = tempfile::Builder::new().prefix("nu").tempdir().unwrap();
    let plane = Arc::new(NetPlane::new(dir.path(), Arc::new(KeptLink::default())));
    let socket = dir.path().join("net.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let connect = |account| {
        let resume: crate::subsystems::ResumeAnswer = Arc::new(|_, _| {});
        NetConnection::connect(&socket, &plane, resume, Some(account))
    };
    connect(own).unwrap().end();
    let refused = connect(own + 1);
    if own == 0 {
        // Root reads everything anyway.
        refused.unwrap().end();
        return;
    }
    let error = refused.unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
    listener.accept().unwrap();
    let (mut second, _) = listener.accept().unwrap();
    let mut told = Vec::new();
    std::io::Read::read_to_end(&mut second, &mut told).unwrap();
    assert!(told.is_empty(), "{} bytes", told.len());
}

#[test]
fn a_guest_without_its_mounts_takes_no_new_session_until_every_holder_let_go() {
    let link = Arc::new(KeptLink::default());
    let node = FakeNode::new();
    let plane = NetPlane::new(node.dir.path(), Arc::clone(&link) as _);
    let id = crate::testing::sandbox();
    node.engine().create(node.boot_request(id)).unwrap();
    let row = Arc::new(node.engine().get(id).unwrap().entry().clone());
    plane.seed(&[row]);
    let now = || plane.route(&id).unwrap().data_plane;
    let (open, held) = (wire::DataPlane::Open as i32, wire::DataPlane::Held as i32);
    plane.hold_sessions(id);
    plane.hold_sessions(id);
    assert_eq!(last_route(&link.take()).data_plane, held);
    // The end of another hold does not end these, nor these another.
    plane.open_egress(id).unwrap();
    plane.let_sessions(id);
    assert_eq!(now(), held);
    plane.close_egress(id).unwrap();
    plane.let_sessions(id);
    assert_eq!(now(), held);
    plane.open_egress(id).unwrap();
    assert_eq!(now(), open);
    // One too many changes nothing.
    plane.let_sessions(id);
    assert_eq!(now(), open);
}

fn admission(
    sandbox: agentrun_identity::SandboxId,
    mark: u32,
) -> crate::subsystems::EgressAdmission {
    crate::subsystems::EgressAdmission {
        sandbox,
        epoch: 3,
        mark,
        generation: 1,
        admission: 1,
        policy_digest: "sha256:aa".to_owned(),
        forwards: vec![(2_049, 20_001)],
        exports: None,
        flows: None,
        group: None,
    }
}

#[test]
fn admissions_are_admitted_retired_and_stated_whole_to_a_new_connection() {
    let link = Arc::new(KeptLink::default());
    let dir = tempfile::tempdir().unwrap();
    let plane = NetPlane::new(dir.path(), Arc::clone(&link) as _);
    let sandbox = crate::testing::sandbox();
    plane.admit(&admission(sandbox, 0x8000_0001)).unwrap();
    let mut own = admission(sandbox, 0x8000_0002);
    own.flows = Some(agentrun_domain::FlowLimits::new(None, Some(64)).unwrap());
    plane.admit(&own).unwrap();
    let sent = routes(&link.take());
    let admits: Vec<wire::Admit> = sent
        .into_iter()
        .filter_map(|message| match message {
            wire::to_net::Message::Admit(admit) => Some(admit),
            _ => None,
        })
        .collect();
    assert_eq!(admits.len(), 2);
    assert_eq!(
        (admits[0].open_flows, admits[1].open_flows),
        (None, Some(64))
    );
    let identity = admits[0].identity.clone().unwrap();
    assert_eq!(identity.network_epoch, "e3");
    assert_eq!(identity.sandbox_id, sandbox.to_string());
    assert_eq!(identity.mark, 0x8000_0001);
    let forward = &admits[0].forwards[0];
    assert_eq!(forward.guest.as_ref().unwrap().port, 2_049);
    assert_eq!(forward.host.as_ref().unwrap().address, vec![127, 0, 0, 1]);
    assert_eq!(forward.host.as_ref().unwrap().port, 20_001);

    plane.retire(sandbox, 3, 0x8000_0001).unwrap();
    let retire = routes(&link.take());
    assert!(matches!(
        retire.as_slice(),
        [wire::to_net::Message::Retire(wire::Retire { key: Some(key) })]
            if key.mark == 0x8000_0001 && key.network_epoch == "e3"
    ));
    assert_eq!(plane.retiring(), vec![(3, 0x8000_0001)]);

    // A new connection hears everything whole: the state, then each admission it permits.
    let fresh = Arc::new(KeptLink::default());
    plane.relink(Arc::clone(&fresh) as _);
    let stated = routes(&fresh.take());
    let wire::to_net::Message::State(state) = &stated[0] else {
        panic!("{stated:?}");
    };
    assert_eq!(state.admissions.len(), 1);
    assert_eq!(state.admissions[0].mark, 0x8000_0002);
    assert_eq!(state.retiring.len(), 1);
    assert!(matches!(&stated[1], wire::to_net::Message::Admit(_)));
    assert_eq!(stated.len(), 2);

    // The network process says the retired one is gone.
    plane.retired(&wire::AdmissionKey {
        network_epoch: "e3".to_owned(),
        mark: 0x8000_0001,
    });
    assert!(plane.retiring().is_empty());
}

#[test]
fn a_slots_facts_complete_its_admissions() {
    let link = Arc::new(KeptLink::default());
    let dir = tempfile::tempdir().unwrap();
    let plane = NetPlane::new(dir.path(), Arc::clone(&link) as _);
    let sandbox = crate::testing::sandbox();
    plane.admit(&admission(sandbox, 0x8000_0005)).unwrap();
    let first = routes(&link.take());
    let wire::to_net::Message::Admit(bare) = &first[0] else {
        panic!("{first:?}");
    };
    assert!(
        bare.jail.is_none(),
        "the topology has not told the slot yet"
    );
    plane.set_slot(
        sandbox,
        super::SlotFacts {
            jail: wire::NamespaceIdentity {
                device: 4,
                inode: 4_026_531_840,
            },
            interface: "at42s1".to_owned(),
            listeners: vec![wire::Listener {
                address: vec![192, 0, 0, 8],
                port: 30_001,
            }],
            gateway: std::net::IpAddr::from([10, 0, 0, 1]),
        },
    );
    let again = routes(&link.take());
    let wire::to_net::Message::Admit(full) = &again[0] else {
        panic!("{again:?}");
    };
    assert_eq!(full.interface, "at42s1");
    assert_eq!(full.jail.unwrap().inode, 4_026_531_840);
    assert_eq!(
        full.forwards[0].guest.as_ref().unwrap().address,
        vec![10, 0, 0, 1]
    );
}

#[test]
fn the_route_row_of_an_envd_sandbox_carries_its_sdk_route() {
    let node = FakeNode::new();
    let link = Arc::new(KeptLink::default());
    let plane = Arc::new(NetPlane::new(node.dir.path(), Arc::clone(&link) as _));
    node.engine()
        .store()
        .observe(Arc::clone(&plane) as Arc<dyn RowObserver>);
    let id = crate::testing::sandbox();
    node.engine()
        .create_with_options(
            node.boot_request(id),
            crate::StartOptions {
                start: Some(serde_json::json!({"envd": true})),
                ..crate::StartOptions::default()
            },
        )
        .unwrap();
    let sent = link.take();
    // While it is created the route is closed; once its daemon is ready it opens at epoch 1,
    // with the credential the daemon took.
    assert!(routes(&sent).iter().any(|message| matches!(
        message,
        wire::to_net::Message::Route(wire::RouteChange { route: Some(route) })
            if route.state == wire::Lifecycle::Creating as i32
                && route.sdk.as_ref().is_some_and(|sdk| sdk.credential.is_none())
    )));
    let route = last_route(&sent);
    let sdk = route.sdk.unwrap();
    let entry = node.engine().core.row(&id).unwrap();
    let run = crate::envd::EnvdRun::of(&entry.record).unwrap();
    assert_eq!(sdk.port, 49_983);
    assert_eq!(sdk.epoch, 1);
    assert_eq!(sdk.credential.as_deref(), Some(run.credential.text()));

    // A sandbox of a template that runs no daemon has none.
    let plain = node.create();
    assert!(plane.route(&plain).unwrap().sdk.is_none());
}

#[test]
fn a_closed_sdk_route_is_drained_once_the_owner_acknowledges_its_epoch() {
    let node = FakeNode::new();
    let plane = Arc::new(NetPlane::new(
        node.dir.path(),
        Arc::new(KeptLink::default()),
    ));
    node.engine()
        .store()
        .observe(Arc::clone(&plane) as Arc<dyn RowObserver>);
    let id = node.create();
    let heard = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let hears = Arc::clone(&heard);
    plane.on_sdk_drained(Box::new(move |sandbox, epoch| {
        hears.lock().push((sandbox, epoch))
    }));
    assert!(!plane.sdk_drained(id, 2));
    let closed = wire::SdkClosed {
        sandbox_id: id.to_string(),
        epoch: 2,
    };
    plane.sdk_closed(0, &closed);
    assert_eq!(*heard.lock(), [(id, 2)], "who waits is told");
    assert!(plane.sdk_drained(id, 2));
    assert!(plane.sdk_drained(id, 1), "an earlier epoch drained before");
    assert!(!plane.sdk_drained(id, 3));

    // The sandbox goes while its route drains: what the owner says after that is not kept.
    node.engine().kill(id, crate::testing::mutation()).unwrap();
    plane.sdk_closed(0, &closed);
    assert!(plane.state.lock().drained.is_empty());
    assert_eq!(heard.lock().len(), 1);
}

#[test]
fn a_network_process_that_handed_over_hears_routes_and_reports_sessions_until_it_is_gone() {
    let node = FakeNode::new();
    let first = Arc::new(KeptLink::default());
    let plane = Arc::new(NetPlane::new(node.dir.path(), Arc::clone(&first) as _));
    node.engine()
        .store()
        .observe(Arc::clone(&plane) as Arc<dyn RowObserver>);
    let id = node.create();
    let beat = |idle| wire::Beat {
        activity: vec![wire::Activity {
            sandbox_id: id.to_string(),
            idle: Some(idle),
        }],
        ..wire::Beat::default()
    };
    let busy = || beat(wire::activity::Idle::Busy(wire::Busy {}));
    let closed = wire::SdkClosed {
        sandbox_id: id.to_string(),
        epoch: 2,
    };
    plane.beat(0, &busy());
    // The successor answers the next connection. What the first process relays still counts.
    plane.handed_over(0);
    let second = Arc::new(KeptLink::default());
    let connection = plane.relink(Arc::clone(&second) as _);
    assert_eq!(connection, 1);
    assert!(matches!(
        second.take()[0].message,
        Some(wire::to_net::Message::State(_))
    ));
    assert!(plane.has_open_session(id));
    plane.beat(connection, &beat(wire::activity::Idle::Since(5)));
    assert!(plane.has_open_session(id), "busy at either is busy");
    // Its word on a route that closed says nothing of the calls its successor holds.
    plane.sdk_closed(0, &closed);
    assert!(!plane.sdk_drained(id, 2));
    // Both hear each change of a route, in its order.
    first.take();
    plane.close_egress(id).unwrap();
    plane.open_egress(id).unwrap();
    for link in [&first, &second] {
        let planes: Vec<i32> = routes(&link.take())
            .into_iter()
            .filter_map(|message| match message {
                wire::to_net::Message::Route(change) => change.route.map(|route| route.data_plane),
                _ => None,
            })
            .collect();
        assert_eq!(
            planes,
            [wire::DataPlane::Held as i32, wire::DataPlane::Open as i32]
        );
    }
    // Only the successor's beats prove that the node's traffic is served.
    let proof = plane.served.lock().unwrap().at;
    plane.beat(0, &busy());
    assert_eq!(plane.served.lock().unwrap().at, proof);
    // It is gone: its sessions ended with it, now.
    plane.ended(0);
    assert!(!plane.has_open_session(id));
    assert!(plane.last_session_close_ms(id).unwrap() > 5_000);
    plane.close_egress(id).unwrap();
    assert!(first.take().is_empty());
    plane.sdk_closed(connection, &closed);
    assert!(plane.sdk_drained(id, 2));
    // A connection that breaks leaves nobody beside the next; its sessions are over until the
    // process that still has them says so.
    plane.beat(connection, &busy());
    let connection = plane.relink(Arc::new(KeptLink::default()));
    assert!(!plane.has_open_session(id));
    plane.beat(connection, &busy());
    assert!(plane.has_open_session(id));
}

#[test]
fn a_watched_network_process_that_stops_beating_is_unserved_after_its_grace() {
    let node = FakeNode::new();
    let plane = NetPlane::new(node.dir.path(), Arc::new(KeptLink::default()) as _);
    let later = |secs| Instant::now() + Duration::from_secs(secs);
    assert!(
        !plane.unserved_at(later(3_600)),
        "a node that watches no network process is never unserved"
    );
    plane.watch_link();
    assert!(!plane.unserved(), "the grace starts with the watch");
    assert!(!plane.up(), "a watch is no beat");
    assert!(!plane.unserved_at(later(29)));
    assert!(
        plane.unserved_at(later(31)),
        "a network process that never came up is unserved past its grace"
    );
    // A beat proves it serves; the grace counts from the last one.
    let watched = Instant::now();
    std::thread::sleep(Duration::from_millis(20));
    plane.beat(0, &wire::Beat::default());
    assert!(!plane.unserved());
    assert!(
        !plane.unserved_at(watched + super::NET_GRACE + Duration::from_millis(10)),
        "the beat moved the grace past the watch's start"
    );
    assert!(plane.unserved_at(later(31)));
    // Up is by the last beat alone, within a bound of its own.
    assert!(plane.up());
    assert!(plane.up_at(later(1)));
    assert!(!plane.up_at(later(4)));
    // A watch started again (a link dialled again) keeps the last proof.
    plane.watch_link();
    assert!(!plane.unserved_at(watched + super::NET_GRACE + Duration::from_millis(10)));
}

#[test]
fn a_route_says_what_the_row_says_and_asks_no_file() {
    let node = FakeNode::new();
    let id = node.create();
    let row = node.engine().store().row(&id).unwrap();
    let guests = |profile| super::Guests::new("/nowhere", profile);
    let nowhere = &guests(&agentrun_artifact_format::profile::LINUX);
    let route = super::route_of(nowhere, &row, false).unwrap();
    assert_eq!(route.desktop, None);
    assert_eq!(route.desktop_system(), wire::DesktopSystem::Unspecified);
    // Whose desktop it is, the route of a paused sandbox says too.
    let mut rests = (*row).clone();
    rests.state = NodeState::Paused;
    for (profile, system) in [
        (
            &agentrun_artifact_format::profile::MACOS,
            wire::DesktopSystem::Macos,
        ),
        (
            &agentrun_artifact_format::profile::ANDROID,
            wire::DesktopSystem::Android,
        ),
        // A Windows desktop is a service of the guest's network.
        (
            &agentrun_artifact_format::profile::WINDOWS,
            wire::DesktopSystem::Unspecified,
        ),
    ] {
        let route = super::route_of(&guests(profile), &rests, false).unwrap();
        assert_eq!(route.desktop_system(), system, "{}", profile.name);
    }
    let mut shows = (*row).clone();
    shows.record.display = true;
    let desktop = super::route_of(nowhere, &shows, false).unwrap().desktop;
    let backend = row.record.backend_id.unwrap();
    let framebuffer = format!("/nowhere/vms/{backend}/framebuffer");
    assert_eq!(desktop.unwrap().framebuffer, framebuffer.into_bytes());
}

#[test]
fn a_run_whose_vmm_named_a_framebuffer_is_routed_with_its_display() {
    let node = FakeNode::new();
    let id = node.create();
    let backend = node.engine().get(id).unwrap().backend_id().unwrap();
    let core = &node.engine().core;
    assert!(!core.shows_display(backend));
    let run_dir = agentrun_vmm_driver::jail::run_dir::RunDir::new(node.dir.path(), backend);
    std::fs::create_dir_all(run_dir.path()).unwrap();
    std::fs::write(run_dir.framebuffer(), b"").unwrap();
    assert!(core.shows_display(backend));
}

#[test]
fn a_link_replaced_between_commits_misses_no_route() {
    const LINKS: usize = 200;
    let node = FakeNode::new();
    let plane = Arc::new(NetPlane::new(
        node.dir.path(),
        Arc::new(KeptLink::default()) as _,
    ));
    node.engine()
        .store()
        .observe(Arc::clone(&plane) as Arc<dyn RowObserver>);
    let id = node.create();
    let row = node.engine().store().row(&id).unwrap();
    let mut last = Arc::new(KeptLink::default());
    std::thread::scope(|scope| {
        let commits = scope.spawn(|| {
            for at in 0..LINKS * 5 {
                let mut next = (*row).clone();
                next.record.lifecycle.auto_resume = at % 2 == 0;
                plane.committed(&agentrun_node_store::RowChange {
                    shard: 0,
                    sandbox_id: id,
                    before: None,
                    after: Some(Arc::new(next)),
                });
            }
        });
        for _ in 0..LINKS {
            last = Arc::new(KeptLink::default());
            plane.relink(Arc::clone(&last) as _);
        }
        commits.join().unwrap();
    });
    let told = routes(&last.take())
        .into_iter()
        .rev()
        .find_map(|message| match message {
            wire::to_net::Message::Route(change) => change.route,
            wire::to_net::Message::State(state) => state.routes.into_iter().next(),
            _ => None,
        });
    assert_eq!(told, plane.route(&id));
}

/// The number of the ask that `link` was sent, once it was.
fn asked_on(link: &KeptLink) -> u64 {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        for message in routes(&link.take()) {
            if let wire::to_net::Message::Idle(ask) = message {
                return ask.ask;
            }
        }
        assert!(Instant::now() < until, "nobody was asked");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn every_process_that_opens_sessions_is_asked_whether_a_sandbox_is_idle() {
    use crate::subsystems::IdleHold;
    let long = Duration::from_secs(10);
    let node = FakeNode::new();
    let first = Arc::new(KeptLink::default());
    let plane = Arc::new(NetPlane::new(node.dir.path(), Arc::clone(&first) as _));
    let id = crate::testing::sandbox();
    let says = |ask, idle: Option<wire::activity::Idle>| wire::IdleAnswer {
        ask,
        activity: idle.map(|idle| wire::Activity {
            sandbox_id: id.to_string(),
            idle: Some(idle),
        }),
    };
    let busy = || Some(wire::activity::Idle::Busy(wire::Busy {}));
    // Nobody opens a session on a node that watches no network process.
    assert!(plane.answers());
    assert_eq!(plane.hold_if_idle(id, long), IdleHold::Held);
    assert!(first.take().is_empty());
    // One that never beat is not asked.
    plane.watch_link();
    assert!(!plane.answers());
    assert_eq!(plane.hold_if_idle(id, long), IdleHold::Unanswered);
    assert!(first.take().is_empty());
    plane.beat(0, &wire::Beat::default());
    assert!(plane.answers());

    let asks = |within| {
        let plane = Arc::clone(&plane);
        std::thread::spawn(move || plane.hold_if_idle(id, within))
    };
    for (idle, expected, closed) in [
        (None, IdleHold::Held, None),
        (
            Some(wire::activity::Idle::Since(7)),
            IdleHold::Held,
            Some(7_000),
        ),
        (busy(), IdleHold::InUse, None),
    ] {
        let asker = asks(long);
        plane.idle(0, &says(asked_on(&first), idle));
        assert_eq!(asker.join().unwrap(), expected);
        assert_eq!(plane.last_session_close_ms(id), closed);
    }
    // An answer that comes too late is heard all the same, and ends no later ask.
    let late = {
        let asker = asks(Duration::from_millis(20));
        let ask = asked_on(&first);
        assert_eq!(asker.join().unwrap(), IdleHold::Unanswered);
        ask
    };
    let asker = asks(long);
    let ask = asked_on(&first);
    assert_ne!(ask, late);
    plane.idle(0, &says(late, busy()));
    plane.idle(0, &says(ask, Some(wire::activity::Idle::Since(8))));
    assert_eq!(asker.join().unwrap(), IdleHold::Held);

    // Between two processes nobody can say it; then both have to.
    plane.handed_over(0);
    assert!(!plane.answers());
    let second = Arc::new(KeptLink::default());
    let connection = plane.relink(Arc::clone(&second) as _);
    assert!(plane.answers());
    let asker = asks(long);
    plane.idle(connection, &says(asked_on(&second), None));
    plane.idle(0, &says(asked_on(&first), busy()));
    assert_eq!(
        asker.join().unwrap(),
        IdleHold::InUse,
        "a session of the one that leaves"
    );
}

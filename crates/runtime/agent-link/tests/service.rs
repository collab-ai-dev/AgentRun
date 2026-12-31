//! The binding of a guest's service on the management port, against a fake VMM: when the node asks
//! again, what each request says, and which answers end the wait.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use agentrun_agent_link::{
    AgentLink, Error, LinkConfig, ServiceBinding, ServiceStart, VsockTarget,
};
use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::operations::{AgentRequest, GuestAddress, GuestNativeNetwork};
use agentrun_guest_wire::transport::AGENT_PORT;
use support::{Agent, Bind, Vmm};
use tokio::time::Instant;

struct Guest {
    _dir: tempfile::TempDir,
    vmm: Arc<Vmm>,
    link: AgentLink,
}

/// A guest whose management port answers `answers` first, and then as it is asked.
fn guest(answers: impl IntoIterator<Item = Bind>) -> Guest {
    let dir = tempfile::tempdir().unwrap();
    let vmm = Vmm::start(dir.path(), Arc::new(Agent::default()));
    vmm.agent.binding_answers.lock().extend(answers);
    let socket = vmm.socket.clone();
    let config = LinkConfig {
        attempt_timeout: Duration::from_millis(50),
        ..LinkConfig::default()
    };
    Guest {
        _dir: dir,
        vmm,
        link: AgentLink::new(VsockTarget::Hybrid { socket }, AGENT_PORT, config),
    }
}

fn soon() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

fn binding(start: ServiceStart) -> ServiceBinding {
    ServiceBinding {
        instance_id: "vmm-1".into(),
        sandbox_id: "sandbox-1".into(),
        network: Some(GuestNativeNetwork {
            mtu: 1_500,
            gateway_mac: "02:53:42:00:00:01".into(),
            ipv4: Some(GuestAddress {
                address: "10.0.0.2".into(),
                prefix_len: 30,
                gateway: "10.0.0.1".into(),
            }),
            ipv6: None,
            dns: Some("10.0.0.1".into()),
        }),
        start,
    }
}

fn resume() -> ServiceStart {
    ServiceStart::Resume {
        tenancy: 3,
        generation: 7,
        restore_id: "4f2c0a9e8b7d4c3a9f1e2d3c4b5a6978".into(),
        entropy: [0xa5; 32],
    }
}

/// The clock that each request told the guest.
fn clocks(guest: &Guest) -> Vec<u64> {
    guest
        .vmm
        .agent
        .binding_asked
        .lock()
        .iter()
        .map(|request| match request {
            AgentRequest::ServiceBootstrap(asked) => asked.wall_clock_unix_nanos,
            AgentRequest::ServiceResume(asked) => asked.wall_clock_unix_nanos,
            other => panic!("{other:?}"),
        })
        .collect()
}

#[tokio::test]
async fn a_booting_guest_is_asked_until_it_is_bound_each_time_with_the_clock_of_the_moment() {
    let guest = guest([Bind::Refused(AgentErrorCode::Internal, true); 7]);
    // The guest's system boots: its port is not there yet.
    guest.vmm.refuse_first.store(4, Ordering::SeqCst);
    let asked = binding(ServiceStart::Boot);
    let bound = guest.link.bind_service(&asked, soon()).await.unwrap();
    assert_eq!((bound.connects, bound.sends), (5, 8), "one connection asks");
    // 1, 2, 4 ... 64 ms between them: soon at first.
    assert!(bound.request >= Duration::from_millis(127), "{bound:?}");

    let clocks = clocks(&guest);
    assert!(clocks.windows(2).all(|two| two[0] < two[1]), "{clocks:?}");
    let sent = guest.vmm.agent.binding_asked.lock();
    let AgentRequest::ServiceBootstrap(sent) = sent.last().unwrap() else {
        panic!("{sent:?}")
    };
    assert!(!sent.adopt);
    assert_eq!(
        (&sent.instance_id, &sent.sandbox_id, &sent.network),
        (&asked.instance_id, &asked.sandbox_id, &asked.network)
    );
}

#[tokio::test]
async fn a_restored_guest_is_bound_to_its_new_run_with_one_draw_of_randomness() {
    let guest = guest([Bind::Refused(AgentErrorCode::Conflict, true)]);
    let asked = binding(resume());
    guest.link.bind_service(&asked, soon()).await.unwrap();
    let sent = guest.vmm.agent.binding_asked.lock();
    let resumes: Vec<_> = sent
        .iter()
        .map(|request| match request {
            AgentRequest::ServiceResume(asked) => asked,
            other => panic!("{other:?}"),
        })
        .collect();
    let [first, second] = &resumes[..] else {
        panic!("{resumes:?}")
    };
    assert_eq!((second.tenancy, second.generation), (3, 7));
    assert_eq!(second.restore_id, "4f2c0a9e8b7d4c3a9f1e2d3c4b5a6978");
    assert_eq!(second.entropy, "a5".repeat(32));
    assert_eq!(first.entropy, second.entropy);
    // The randomness is the guest's secret: what the node logs of a binding leaves it out.
    assert!(!format!("{asked:?}").contains("165"), "{asked:?}");
}

#[tokio::test]
async fn an_adoption_names_the_binding_and_changes_no_network() {
    let guest = guest([]);
    let asked = binding(ServiceStart::Adopt);
    guest.link.bind_service(&asked, soon()).await.unwrap();
    let sent = guest.vmm.agent.binding_asked.lock();
    let AgentRequest::ServiceBootstrap(sent) = &sent[0] else {
        panic!("{sent:?}")
    };
    assert!(sent.adopt && sent.network.is_none());
}

#[tokio::test]
async fn an_answer_that_is_no_binding_to_this_run_ends_the_wait_at_once() {
    let refused = guest([Bind::Refused(AgentErrorCode::InvalidRequest, false)]);
    let asked = binding(ServiceStart::Boot);
    let error = refused.link.bind_service(&asked, soon()).await.unwrap_err();
    assert!(error.refusal().is_some(), "{error:?}");
    assert!(error.disqualifies() && error.to_string().contains("not bound"));
    assert_eq!(refused.vmm.agent.binding_asked.lock().len(), 1);

    for start in [ServiceStart::Boot, resume()] {
        let guest = guest([Bind::AnotherInstance]);
        let error = guest
            .link
            .bind_service(&binding(start), soon())
            .await
            .unwrap_err();
        assert!(matches!(error, Error::NotAsSpecified { .. }), "{error:?}");
        assert!(error.disqualifies());
    }
}

#[tokio::test]
async fn a_boot_that_got_no_answer_is_asked_again_and_a_resume_is_waited_for() {
    let asked_again = guest([Bind::Silent]);
    let asked = binding(ServiceStart::Boot);
    let bound = asked_again.link.bind_service(&asked, soon()).await.unwrap();
    assert_eq!((bound.connects, bound.sends), (2, 2));

    // A copy takes away the desktop access it was copied with, which can take a minute.
    let waited_for = guest([Bind::Silent]);
    let error = waited_for
        .link
        .bind_service(
            &binding(resume()),
            Instant::now() + Duration::from_millis(400),
        )
        .await
        .unwrap_err();
    assert_eq!(waited_for.vmm.agent.binding_asked.lock().len(), 1);
    assert!(matches!(error, Error::NotBound { .. }), "{error:?}");
    assert!(!error.disqualifies());
}

#[tokio::test]
async fn a_guest_that_stays_unready_ends_at_the_deadline_with_its_last_reason() {
    let guest = guest(vec![Bind::Refused(AgentErrorCode::Internal, true); 64]);
    let started = Instant::now();
    let error = guest
        .link
        .bind_service(
            &binding(ServiceStart::Boot),
            Instant::now() + Duration::from_millis(250),
        )
        .await
        .unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(error.to_string().contains("not bound"), "{error}");
}

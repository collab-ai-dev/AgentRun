use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::operations::GuestAddress;

use super::*;
use crate::net::{Outcome, Step};

/// A system that records what a binding does and runs no command.
#[derive(Default)]
struct Recorder {
    clocks: Mutex<Vec<u64>>,
    entropy: Mutex<Vec<[u8; 32]>>,
    commands: Mutex<Vec<String>>,
    notes: Mutex<Vec<String>>,
    no_service: bool,
}

impl CommandRunner for Recorder {
    fn run(&self, step: &Step) -> std::io::Result<Outcome> {
        let line = step.describe();
        self.commands.lock().push(line.clone());
        let stdout = if line == "networksetup -listnetworkserviceorder" && !self.no_service {
            "(1) Ethernet\n(Hardware Port: Ethernet, Device: en0)\n".to_string()
        } else {
            String::new()
        };
        Ok(Outcome {
            success: true,
            stdout,
            stderr: String::new(),
        })
    }
}

impl ServiceSystem for Recorder {
    fn set_clock(&self, unix_nanos: u64) -> std::io::Result<()> {
        self.clocks.lock().push(unix_nanos);
        Ok(())
    }

    fn mix_entropy(&self, bytes: &[u8; 32]) -> std::io::Result<()> {
        self.entropy.lock().push(*bytes);
        Ok(())
    }

    fn runner(&self) -> &dyn CommandRunner {
        self
    }

    fn note(&self, line: &str) {
        self.notes.lock().push(line.to_string());
    }
}

fn network(address: &str, gateway: &str) -> GuestNativeNetwork {
    GuestNativeNetwork {
        mtu: 1500,
        gateway_mac: "02:00:00:00:00:01".to_string(),
        ipv4: Some(GuestAddress {
            address: address.to_string(),
            prefix_len: 24,
            gateway: gateway.to_string(),
        }),
        ipv6: None,
        dns: None,
    }
}

fn bootstrap(network: Option<GuestNativeNetwork>) -> ServiceBootstrap {
    ServiceBootstrap {
        instance_id: "vm-1".to_string(),
        network,
        adopt: false,
        sandbox_id: "sbx".to_string(),
        wall_clock_unix_nanos: 1_700_000_000_123_456_789,
    }
}

fn resume(generation: u64, network: Option<GuestNativeNetwork>) -> ServiceResume {
    ServiceResume {
        instance_id: format!("vm-{generation}"),
        sandbox_id: "sbx".to_string(),
        tenancy: 1,
        generation,
        restore_id: format!("restore-{generation}"),
        wall_clock_unix_nanos: 1_800_000_000_000_000_000 + generation,
        network,
        entropy: "0f".repeat(32),
    }
}

fn service() -> (Service, Arc<Recorder>) {
    let recorder = Arc::new(Recorder::default());
    (Service::new(recorder.clone()), recorder)
}

#[tokio::test]
async fn a_bootstrap_sets_the_clock_then_the_network_and_binds() {
    let (service, recorder) = service();
    assert!(!service.bound());
    let answer = service
        .bootstrap(bootstrap(Some(network("10.0.0.2", "10.0.0.1"))))
        .await
        .unwrap();
    assert_eq!(answer.instance_id, "vm-1");
    assert_eq!(answer.sandbox_id, "sbx");
    assert!(service.bound());
    assert_eq!(*recorder.clocks.lock(), vec![1_700_000_000_123_456_789]);
    let commands = recorder.commands.lock().clone();
    assert_eq!(commands[0], "networksetup -listnetworkserviceorder");
    assert!(
        commands.contains(
            &"networksetup -setmanual Ethernet 10.0.0.2 255.255.255.0 10.0.0.1".to_string()
        )
    );
    assert!(recorder.notes.lock()[0].starts_with("network applied to `Ethernet` (en0) in "));

    // A repeat answers the same and does nothing again.
    service
        .bootstrap(bootstrap(Some(network("10.0.0.2", "10.0.0.1"))))
        .await
        .unwrap();
    assert_eq!(recorder.clocks.lock().len(), 1);
    assert_eq!(recorder.commands.lock().len(), commands.len());
}

#[tokio::test]
async fn a_bootstrap_whose_network_is_not_there_yet_binds_nothing() {
    let recorder = Arc::new(Recorder {
        no_service: true,
        ..Recorder::default()
    });
    let service = Service::new(recorder.clone());
    let error = service
        .bootstrap(bootstrap(Some(network("10.0.0.2", "10.0.0.1"))))
        .await
        .unwrap_err();
    assert!(error.retryable);
    assert!(!service.bound());
    assert!(recorder.notes.lock()[0].starts_with("network apply failed after "));
}

#[tokio::test]
async fn an_invalid_network_is_refused_before_anything_changes() {
    let (service, recorder) = service();
    let mut bad = network("10.0.0.2", "10.0.0.1");
    bad.mtu = 900;
    let error = service.bootstrap(bootstrap(Some(bad))).await.unwrap_err();
    assert_eq!(error.code, AgentErrorCode::InvalidRequest);
    assert!(recorder.clocks.lock().is_empty());
    assert!(recorder.commands.lock().is_empty());
}

#[tokio::test]
async fn a_resume_mixes_entropy_sets_the_clock_and_moves_the_network() {
    let (service, recorder) = service();
    service
        .bootstrap(bootstrap(Some(network("10.0.0.2", "10.0.0.1"))))
        .await
        .unwrap();
    recorder.commands.lock().clear();
    let answer = service
        .resume(resume(2, Some(network("10.1.0.2", "10.1.0.1"))))
        .await
        .unwrap();
    assert_eq!(answer.generation, 2);
    assert_eq!(answer.restore_id, "restore-2");
    assert_eq!(*recorder.entropy.lock(), vec![[0x0f; 32]]);
    assert_eq!(
        recorder.clocks.lock().last(),
        Some(&(1_800_000_000_000_000_000 + 2))
    );
    let commands = recorder.commands.lock().clone();
    assert_eq!(commands[1], "arp -d 10.0.0.1");
    assert_eq!(commands.last().unwrap(), "killall -HUP mDNSResponder");

    // The same network again applies nothing; the same run again only mixes in once more, which
    // costs nothing, where leaving it out could.
    recorder.commands.lock().clear();
    service
        .resume(resume(3, Some(network("10.1.0.2", "10.1.0.1"))))
        .await
        .unwrap();
    assert!(recorder.commands.lock().is_empty());
    service
        .resume(resume(3, Some(network("10.1.0.2", "10.1.0.1"))))
        .await
        .unwrap();
    assert_eq!(recorder.entropy.lock().len(), 3);
    assert!(recorder.commands.lock().is_empty());
    let clocks = recorder.clocks.lock().len();
    let stale = service.resume(resume(1, None)).await.unwrap_err();
    assert_eq!(stale.code, AgentErrorCode::Conflict);
    assert_eq!(
        (recorder.entropy.lock().len(), recorder.clocks.lock().len()),
        (3, clocks),
        "a refused resume changes nothing"
    );
}

#[tokio::test]
async fn an_agent_that_started_again_binds_no_restored_run() {
    let (service, recorder) = service();
    let error = service.resume(resume(2, None)).await.unwrap_err();
    assert_eq!(error.code, AgentErrorCode::Conflict);
    assert!(!service.bound());
    assert!(recorder.entropy.lock().is_empty() && recorder.clocks.lock().is_empty());
}

#[tokio::test]
async fn a_resume_refuses_entropy_that_is_not_32_bytes() {
    let (service, recorder) = service();
    let mut bad = resume(2, None);
    bad.entropy = "00".to_string();
    let error = service.resume(bad).await.unwrap_err();
    assert_eq!(error.code, AgentErrorCode::InvalidRequest);
    assert!(recorder.entropy.lock().is_empty());
    assert!(!service.bound());
}

#[tokio::test]
async fn each_new_run_ends_the_captured_one_once_and_says_whether_it_is_a_copy() {
    let (service, _) = service();
    let ended = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&ended);
    service.at_new_run(move |copy| seen.lock().push(copy));
    service.bootstrap(bootstrap(None)).await.unwrap();
    assert_eq!(service.restore_id(), None);
    for _ in 0..2 {
        service.resume(resume(2, None)).await.unwrap();
    }
    assert_eq!(
        *ended.lock(),
        [false],
        "a repeat of the resume ends nothing"
    );
    assert_eq!(service.restore_id().as_deref(), Some("restore-2"));
    let copy = ServiceResume {
        sandbox_id: "another".to_string(),
        ..resume(1, None)
    };
    service.resume(copy).await.unwrap();
    assert_eq!(*ended.lock(), [false, true]);
}

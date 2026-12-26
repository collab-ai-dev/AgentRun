use agentrun_cp_admin::facts::RosterState;

use agentrun_cp_admin::facts::script::{self, OWN_BEAT_SECS, Stage, TENANT, WARM_KEY, Word};

use super::*;
use crate::exec::poll_once;

const SANDBOX: &str = "ar1-aaaaaaaa-0000000000000000000000001-00000001";

fn record(node: &str, uid: u8) -> NodeRecord {
    let value = serde_json::json!({
        "instance": {"node_id": node, "instance_uid": agentrun_identity::Uuid::from_bytes([uid; 16]).to_string()},
        "node_tag": "nodeaaaa",
        "control_address": "https://n:1",
        "data_plane_address": "https://n:2",
        "fact_address": "https://n:3",
        "admitted": true,
        "beat_interval_secs": 1,
        "updated_at": 0,
        "catalog": {"revision": 1, "descriptors": []},
        "capabilities": [],
        "allocatable": {},
        "network": {
            "egress_connect_v4": true, "egress_connect_v6": false, "nat64": false,
            "native_guest_families": ["ipv4"], "dns": true, "mtu": 1500,
            "probe_generation": 1, "observed_at": 0, "valid_until": 0
        },
        "cpu": {"vendor": "v", "family": "6", "model": "1", "current_template": "t", "qualified_templates": []},
        "restore_format": null,
        "remote_memory": [],
        "rootfs": []
    });
    serde_json::from_value(value).unwrap()
}

fn frame(at_ms: i64) -> StreamFrame {
    StreamFrame {
        at_ms,
        roster: vec![RosterSandbox {
            sandbox_id: SANDBOX.to_owned(),
            tenant_id: "aaaaaaaa".to_owned(),
            tenancy: 0,
            execution: None,
            state: RosterState::Running,
            expires_at_ms: Some(at_ms + 1_000),
            own_tag: true,
        }],
        warm: Vec::new(),
        drain: Drain::Open,
        beat_ms: 1_000,
    }
}

#[test]
fn a_stream_is_evidence_once_its_first_frame_arrived() {
    let io = AdminIo::default();
    let facts = SimFacts::new(io.clone());
    let a = record("node-a", 1);
    facts.watch(std::slice::from_ref(&a));
    let node = NodeIdentity::of(&a);
    assert_eq!(facts.watched().len(), 1);
    let view = &facts.views()[0];
    assert!(!view.verified && view.roster.is_none());
    // No verified stream: a probe is no evidence, and asks nothing.
    assert_eq!(
        poll_once(facts.probe(&node, Duration::from_secs(5))),
        Some(Probe::NoStream)
    );
    assert!(io.take().is_empty());
    facts.deliver(&node, frame(5_000));
    let view = &facts.views()[0];
    assert!(view.verified && view.open && view.live(5_500));
    assert!(!view.live(9_000), "three beats of silence");
    assert_eq!(view.fresh_roster(5_500).unwrap().len(), 1);
    // A verified stream's probe waits for the simulation's answer.
    let probe = facts.probe(&node, Duration::from_secs(5));
    let mut probe = std::pin::pin!(probe);
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    assert!(probe.as_mut().poll(&mut cx).is_pending());
    let mut requests = io.take();
    assert_eq!(requests.len(), 1);
    let AdminRequest::Probe { slot, .. } = requests.remove(0) else {
        panic!("a probe");
    };
    slot.fill(Probe::Answered { at_ms: 5_100 });
    assert_eq!(
        probe.as_mut().poll(&mut cx),
        std::task::Poll::Ready(Probe::Answered { at_ms: 5_100 })
    );
    // A host that went down leaves its view with no newer frame.
    facts.ended(&node);
    assert!(!facts.views()[0].live(5_500));
    // A watch keeps only what it names; a release forgets every stream.
    let b = record("node-b", 2);
    facts.watch(std::slice::from_ref(&b));
    assert_eq!(
        facts.watched().into_iter().collect::<Vec<_>>(),
        vec![NodeIdentity::of(&b)]
    );
    facts.deliver(&node, frame(6_000));
    assert!(
        facts.views().iter().all(|v| v.node != node),
        "a frame of an unwatched stream is dropped"
    );
    facts.release();
    assert!(facts.views().is_empty());
}

#[test]
fn verbs_with_no_workload_are_refused_unsupported() {
    let nodes = SimNodes {
        io: AdminIo::default(),
    };
    let target = NodeTarget::of(&record("node-a", 1));
    let refused =
        poll_once(nodes.disposition(&target, agentrun_identity::Uuid::from_bytes([1; 16])))
            .unwrap()
            .unwrap_err();
    assert_eq!(refused.status(), Some(422));
    assert!(refused.is_final());
}

#[test]
fn each_loop_has_its_period() {
    let settings = Settings::default();
    assert_eq!(AdminLoop::Tenure.period(&settings), settings.lease_ttl / 3);
    assert_eq!(AdminLoop::Master.period(&settings), settings.interval);
    assert_eq!(AdminLoop::Warm.period(&settings), settings.warm.interval);
}

/// A simulated node that plays the script of a node's life.
struct Theatre {
    io: AdminIo,
    facts: SimFacts,
    now_ms: i64,
    speaks: bool,
    said: Option<NodeIdentity>,
}

impl Stage for Theatre {
    type Facts = SimFacts;

    fn facts(&self) -> &SimFacts {
        &self.facts
    }

    fn record(&self) -> NodeRecord {
        record("node-a", 1)
    }

    fn other_address(&self) -> String {
        "https://elsewhere:3".to_owned()
    }

    fn sandbox(&self) -> String {
        SANDBOX.to_owned()
    }

    async fn says(&mut self, instance_uid: agentrun_identity::Uuid, word: Word, _: bool) {
        self.speaks = true;
        self.now_ms += 1;
        let mut said = StreamFrame {
            drain: word.drain,
            beat_ms: i64::try_from(OWN_BEAT_SECS).unwrap() * 1_000,
            ..frame(self.now_ms)
        };
        said.roster.retain(|_| word.is_running);
        said.warm = (word.stock > 0)
            .then(|| WarmHolding {
                tenant_id: TENANT.to_owned(),
                key: WARM_KEY.to_owned(),
                ready: word.stock,
                creating: 0,
                oldest_ready_age_secs: None,
            })
            .into_iter()
            .collect();
        let node = NodeIdentity {
            node_id: "node-a".to_owned(),
            instance_uid,
        };
        self.facts.deliver(&node, said);
        self.said = Some(node);
    }

    async fn falls_silent(&mut self) {
        self.speaks = false;
    }

    async fn breaks(&mut self) {
        self.facts.ended(self.said.as_ref().unwrap());
    }

    async fn probe(&self, node: &NodeIdentity, within: Duration) -> Probe {
        let answer = async {
            for request in self.io.take() {
                let AdminRequest::Probe { slot, .. } = request else {
                    panic!("{request:?}");
                };
                slot.fill(match self.speaks {
                    true => Probe::Answered { at_ms: self.now_ms },
                    false => Probe::Unreachable,
                });
            }
        };
        tokio::join!(self.facts.probe(node, within), answer).0
    }
}

#[tokio::test(start_paused = true)]
async fn simulated_streams_say_of_a_node_what_the_script_says() {
    let io = AdminIo::default();
    let mut theatre = Theatre {
        facts: SimFacts::new(io.clone()),
        io,
        now_ms: 5_000,
        speaks: true,
        said: None,
    };
    script::play(&mut theatre).await;
}

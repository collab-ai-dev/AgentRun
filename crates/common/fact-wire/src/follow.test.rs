use agentrun_identity::{SandboxId, TenantId};

use super::*;
use crate::node::v1::fact_request::Body;
use crate::node::v1::node_fact::Payload;
use crate::test_support::{Roster, Row, ScriptedNode, full_report, inventory, key, tenant};

const BEAT: Duration = Duration::from_secs(5);

#[derive(Debug, Default)]
struct Seen {
    opened: bool,
    events: Vec<&'static str>,
    held: usize,
}

impl FactSink for Seen {
    fn opened(&mut self, outbound: Outbound) {
        self.opened = true;
        assert!(outbound.ack(0));
    }

    fn frame(&mut self, consumer: &FactConsumer, event: FactEvent, _: u64) {
        self.events.push(match event {
            FactEvent::Inventory { .. } => "inventory",
            FactEvent::State(_) => "state",
            FactEvent::Gap { .. } => "gap",
            FactEvent::Roster(_) => "roster",
        });
        self.held = consumer.roster().map_or(0, crate::RosterView::len);
    }
}

fn tag(text: &str) -> NodeTag {
    NodeTag::parse(text).unwrap()
}

/// Follows `node` while `script` runs; answers why the stream ended and what the sink saw. The
/// script's frames reach the reader in order; the stream may end before it.
async fn run<F>(node: &ScriptedNode, of: &str, ends_silent: bool, script: F) -> (StreamEnd, Seen)
where
    F: Future<Output = ()>,
{
    let dialled = key("node-a", 1);
    let mut seen = Seen::default();
    let ask = Ask {
        node: &dialled,
        tag: tag(of),
        consumer_id: "test",
        sections: &[facts::StateSection::Host],
        beat: BEAT,
        ends_silent,
    };
    let channel = node.channel();
    let end = {
        let stream = follow(channel, "token", ask, &mut seen);
        tokio::pin!(stream);
        let script = async {
            while node.streams() == 0 {
                tokio::task::yield_now().await;
            }
            script.await;
        };
        tokio::pin!(script);
        tokio::select! {
            end = &mut stream => end,
            () = &mut script => stream.await,
        }
    };
    (end, seen)
}

fn beat(state_seq: u64, base_seq: u64) -> Payload {
    Payload::State(facts::StateReport {
        state_seq,
        base_seq,
        beat_seq: state_seq,
        ..facts::StateReport::default()
    })
}

fn full(state_seq: u64) -> Payload {
    Payload::State(full_report(state_seq, 1, &[], &[]))
}

async fn open(node: &ScriptedNode, roster: &mut Roster) {
    node.put(Payload::Inventory(inventory("node-a", 1))).await;
    node.put(full(1)).await;
    node.put(roster.reset()).await;
}

fn sandbox(owner: TenantId, n: u128) -> SandboxId {
    SandboxId::new(owner, n, tag("node0001"))
}

#[tokio::test(start_paused = true)]
async fn a_stream_opens_with_the_inventory_the_state_and_the_roster() {
    let node = ScriptedNode::default();
    let mut roster = Roster::new(tag("node0001"));
    let row = |n| Row {
        sandbox: sandbox(tenant(0), n),
        state: 3,
        tenancy: 0,
        seq: 1,
    };
    let (end, seen) = run(&node, "node0001", true, async {
        open(&node, &mut roster).await;
        node.put(roster.change(&[row(1), row(2)], &[])).await;
        node.put(roster.change(&[], &[row(1).sandbox])).await;
        node.cut();
    })
    .await;
    assert_eq!(end, StreamEnd::Ended);
    assert!(seen.opened);
    let events = ["inventory", "state", "roster", "roster", "roster"];
    assert_eq!((&seen.events[..], seen.held), (&events[..], 1));
    let Some(Body::Subscribe(asked)) = node.asked().into_iter().next() else {
        panic!("the first frame subscribes");
    };
    assert_eq!(
        (asked.consumer_id.as_str(), asked.roster_cursor),
        ("test", 0)
    );
}

#[tokio::test(start_paused = true)]
async fn a_node_with_another_tag_is_not_believed() {
    let node = ScriptedNode::default();
    let mut roster = Roster::new(tag("node0001"));
    let (end, seen) = run(&node, "node0009", true, open(&node, &mut roster)).await;
    assert!(matches!(end, StreamEnd::Refused(_)), "{end}");
    assert!(seen.events.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_roster_before_the_state_is_refused() {
    let node = ScriptedNode::default();
    let mut roster = Roster::new(tag("node0001"));
    let (end, seen) = run(&node, "node0001", true, async {
        node.put(Payload::Inventory(inventory("node-a", 1))).await;
        node.put(roster.reset()).await;
    })
    .await;
    assert!(matches!(end, StreamEnd::Refused(_)), "{end}");
    assert_eq!(seen.events, ["inventory"]);
}

#[tokio::test(start_paused = true)]
async fn a_roster_that_does_not_add_up_ends_the_stream() {
    let node = ScriptedNode::default();
    let mut roster = Roster::new(tag("node0001"));
    let (end, seen) = run(&node, "node0001", true, async {
        open(&node, &mut roster).await;
        let Payload::Roster(mut wrong) = roster.change(&[], &[]) else {
            unreachable!()
        };
        wrong.count += 1;
        node.put(Payload::Roster(wrong)).await;
    })
    .await;
    assert_eq!(end, StreamEnd::DigestMismatch);
    assert_eq!(seen.events.len(), 3, "the sink never sees it");
}

fn resyncs(node: &ScriptedNode) -> usize {
    let asked = node.asked();
    asked
        .iter()
        .filter(|body| matches!(body, Body::Resync(_)))
        .count()
}

#[tokio::test(start_paused = true)]
async fn a_gap_is_asked_for_once_and_a_full_report_closes_it() {
    let node = ScriptedNode::default();
    let mut roster = Roster::new(tag("node0001"));
    let (end, seen) = run(&node, "node0001", true, async {
        open(&node, &mut roster).await;
        node.put(beat(9, 8)).await;
        node.put(beat(10, 9)).await;
        node.put(full(11)).await;
        // Past the time a stream may stay behind, with a beat in each interval.
        for n in 12..18 {
            tokio::time::sleep(BEAT).await;
            node.put(beat(n, n - 1)).await;
        }
        node.cut();
    })
    .await;
    assert_eq!(end, StreamEnd::Ended);
    assert_eq!(resyncs(&node), 1);
    let gaps = seen.events.iter().filter(|e| **e == "gap").count();
    assert_eq!(gaps, 2);
}

#[tokio::test(start_paused = true)]
async fn a_stream_that_stays_behind_ends_though_its_beats_arrive() {
    let node = ScriptedNode::default();
    let mut roster = Roster::new(tag("node0001"));
    let started = Instant::now();
    let (end, _) = run(&node, "node0001", false, async {
        open(&node, &mut roster).await;
        for n in 9.. {
            node.put(beat(n, n - 1)).await;
            tokio::time::sleep(BEAT).await;
        }
    })
    .await;
    assert_eq!(end, StreamEnd::Behind);
    assert_eq!(started.elapsed().as_secs(), (BEAT * BEATS).as_secs());
    assert_eq!(resyncs(&node), 1);
}

#[tokio::test(start_paused = true)]
async fn silence_ends_a_stream_unless_it_is_evidence() {
    let node = ScriptedNode::default();
    let mut roster = Roster::new(tag("node0001"));
    let started = Instant::now();
    let (end, _) = run(&node, "node0001", true, open(&node, &mut roster)).await;
    assert_eq!(end, StreamEnd::Silent);
    assert_eq!(started.elapsed().as_secs(), (BEAT * BEATS).as_secs());

    let node = ScriptedNode::default();
    let mut roster = Roster::new(tag("node0001"));
    let kept = run(&node, "node0001", false, open(&node, &mut roster));
    let hour = Duration::from_secs(3600);
    assert!(tokio::time::timeout(hour, kept).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn a_call_the_node_refuses_is_an_end() {
    let node = ScriptedNode::default();
    node.refuse(true);
    let (end, seen) = run(&node, "node0001", true, async {}).await;
    assert!(matches!(end, StreamEnd::Transport(_)), "{end}");
    assert!(!seen.opened);
}

#[test]
fn a_node_that_takes_no_stream_is_dialled_less_and_less() {
    let near = |pause: Duration, secs: f64| {
        let ratio = pause.as_secs_f64() / secs;
        assert!((0.74..=1.26).contains(&ratio), "{pause:?} for {secs} s");
    };
    let mut redial = Redial::new(Duration::from_secs(2), Duration::from_secs(15));
    for secs in [2.0, 4.0, 8.0, 15.0, 15.0] {
        near(redial.pause(false), secs);
    }
    near(redial.pause(true), 2.0);
    near(redial.pause(false), 2.0);
    for _ in 0..100 {
        near(
            redial.pause(false),
            15.0_f64.min(2.0 * 2f64.powi(redial.failures as i32 - 1)),
        );
    }
    let pauses: std::collections::BTreeSet<Duration> =
        (0..50).map(|_| redial.pause(true)).collect();
    assert!(pauses.len() > 10, "they are spread");
}

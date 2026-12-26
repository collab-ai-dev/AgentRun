//! One life of a node, and what the reap master's facts must say at each step of it, whatever
//! carries them: the streams of production over real sockets and those of the simulator are held to
//! the same script, so what a simulated worker reads of a node is what a real one would.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::future::Future;
use std::time::Duration;

use agentrun_identity::Uuid;
use agentrun_internal_api::models::NodeRecord;

use super::{Drain, FactView, NodeIdentity, Probe, RosterState};

/// The beat that the node's row states, in seconds.
const ROW_BEAT_SECS: u64 = 3;
/// The beat that the node itself states, in seconds.
pub const OWN_BEAT_SECS: u64 = 5;
/// The tenant of all that the node holds.
pub const TENANT: &str = "aaaaaaaa";
/// The key of its idle stock.
pub const WARM_KEY: &str = "k1";
/// Longer than any step may take.
const SOON: Duration = Duration::from_secs(20);

/// All that a node says of itself at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Word {
    /// Whether its running sandbox is there.
    pub is_running: bool,
    /// Its idle stock, ready to take.
    pub stock: u64,
    /// Its drain.
    pub drain: Drain,
}

/// What a carrier of facts does for the script: it plays the node.
pub trait Stage {
    /// The facts under test.
    type Facts: FactView;

    /// The facts under test.
    fn facts(&self) -> &Self::Facts;

    /// The node's row, admitted and with the first of its addresses.
    fn record(&self) -> NodeRecord;

    /// Another address that the same node answers at.
    fn other_address(&self) -> String;

    /// The ID of the node's running sandbox.
    fn sandbox(&self) -> String;

    /// The node, in its incarnation `instance`, is well and says `word`: on the stream that it
    /// already spoke on, or as its first word on a new one.
    fn says(&mut self, instance: Uuid, word: Word, is_first: bool) -> impl Future<Output = ()>;

    /// The node falls silent, and its connections stay as they are.
    fn falls_silent(&mut self) -> impl Future<Output = ()>;

    /// The connections of the silent node end.
    fn breaks(&mut self) -> impl Future<Output = ()>;

    /// Asks the node on its stream.
    fn probe(&self, node: &NodeIdentity, within: Duration) -> impl Future<Output = Probe>;
}

/// What the facts say of one node.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    /// Every node that has a view, with its incarnation.
    views: Vec<Uuid>,
    view: Option<SeenView>,
    was_heard: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SeenView {
    verified: bool,
    open: bool,
    /// The last frame and the last report are known, and as old as each other or older.
    has_report: bool,
    beat_ms: i64,
    drain: Drain,
    roster: Option<Vec<(String, String, RosterState)>>,
    warm: Vec<(String, String, u64)>,
}

fn seen(facts: &impl FactView, node: &NodeIdentity) -> Seen {
    let views = facts.views();
    let view = views.iter().find(|view| view.node == *node);
    Seen {
        view: view.map(|view| SeenView {
            verified: view.verified,
            open: view.open,
            has_report: view.report_ms.is_some() && view.last_frame_ms >= view.report_ms,
            beat_ms: view.beat_ms,
            drain: view.drain,
            roster: view.roster.as_ref().map(|roster| {
                let rows = roster.iter();
                rows.map(|row| (row.sandbox_id.clone(), row.tenant_id.clone(), row.state))
                    .collect()
            }),
            warm: (view.warm.iter())
                .map(|held| (held.tenant_id.clone(), held.key.clone(), held.ready))
                .collect(),
        }),
        views: views.iter().map(|view| view.node.instance_uid).collect(),
        was_heard: facts.heard_at(node).is_some(),
    }
}

/// A node that is followed and has said nothing on the stream there is.
fn unheard(node: &NodeIdentity, was_heard: bool) -> Seen {
    Seen {
        views: vec![node.instance_uid],
        view: Some(SeenView {
            verified: false,
            open: false,
            has_report: was_heard,
            beat_ms: ROW_BEAT_SECS as i64 * 1_000,
            drain: Drain::Open,
            roster: None,
            warm: Vec::new(),
        }),
        was_heard,
    }
}

fn says(node: &NodeIdentity, sandbox: &str, word: Word) -> Seen {
    let row = (sandbox.to_owned(), TENANT.to_owned(), RosterState::Running);
    let stock = (TENANT.to_owned(), WARM_KEY.to_owned(), word.stock);
    Seen {
        views: vec![node.instance_uid],
        view: Some(SeenView {
            verified: true,
            open: true,
            has_report: true,
            beat_ms: OWN_BEAT_SECS as i64 * 1_000,
            drain: word.drain,
            roster: Some(word.is_running.then_some(row).into_iter().collect()),
            warm: (word.stock > 0).then_some(stock).into_iter().collect(),
        }),
        was_heard: true,
    }
}

const NOTHING: Seen = Seen {
    views: Vec::new(),
    view: None,
    was_heard: false,
};

/// Waits until the facts say `wanted` of `node`.
async fn shows(facts: &impl FactView, node: &NodeIdentity, step: &str, wanted: &Seen) {
    let deadline = tokio::time::Instant::now() + SOON;
    loop {
        let now = seen(facts, node);
        if now == *wanted {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "{step}: {now:#?} instead of {wanted:#?}"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Plays the script on `stage`: panics where its facts say anything else.
pub async fn play(stage: &mut impl Stage) {
    let within = Duration::from_millis(400);
    let mut row = stage.record();
    row.beat_interval_secs = ROW_BEAT_SECS;
    let node = NodeIdentity::of(&row);
    let sandbox = stage.sandbox();
    let busy = Word {
        is_running: true,
        stock: 2,
        drain: Drain::Open,
    };

    // Only an admitted node that says where its facts are is followed.
    let mut refused = row.clone();
    refused.admitted = false;
    let mut nowhere = row.clone();
    nowhere.fact_address = None;
    for (step, records) in [
        ("no node", vec![]),
        ("refused", vec![refused]),
        ("nowhere", vec![nowhere]),
    ] {
        stage.facts().watch(&records);
        shows(stage.facts(), &node, step, &NOTHING).await;
        assert_eq!(stage.probe(&node, within).await, Probe::NoStream, "{step}");
    }

    // A stream is no evidence until its node has said who it is.
    stage.facts().watch(std::slice::from_ref(&row));
    shows(stage.facts(), &node, "dialled", &unheard(&node, false)).await;
    assert_eq!(stage.probe(&node, within).await, Probe::NoStream);
    stage.says(node.instance_uid, busy, true).await;
    shows(stage.facts(), &node, "spoke", &says(&node, &sandbox, busy)).await;
    assert!(matches!(
        stage.probe(&node, SOON).await,
        Probe::Answered { .. }
    ));

    // The last word holds, and to be told of the node again changes nothing.
    let draining = Word {
        stock: 0,
        drain: Drain::Draining,
        ..busy
    };
    let empty = Word {
        is_running: false,
        drain: Drain::Empty,
        ..draining
    };
    for word in [draining, empty, busy] {
        stage.says(node.instance_uid, word, false).await;
        shows(
            stage.facts(),
            &node,
            "a change",
            &says(&node, &sandbox, word),
        )
        .await;
        stage.facts().watch(std::slice::from_ref(&row));
        assert_eq!(seen(stage.facts(), &node), says(&node, &sandbox, word));
    }

    // A silent node's stream keeps its last word, and a probe on it is evidence.
    stage.falls_silent().await;
    assert_eq!(stage.probe(&node, within).await, Probe::Unreachable);
    assert_eq!(seen(stage.facts(), &node), says(&node, &sandbox, busy));
    // With its stream all it said is gone, but for when it was heard last.
    let heard = stage.facts().heard_at(&node);
    stage.breaks().await;
    shows(stage.facts(), &node, "broke", &unheard(&node, true)).await;
    assert_eq!(stage.probe(&node, within).await, Probe::NoStream);
    assert_eq!(stage.facts().heard_at(&node), heard);
    stage.says(node.instance_uid, draining, true).await;
    let back = says(&node, &sandbox, draining);
    shows(stage.facts(), &node, "came back", &back).await;
    assert!(stage.facts().heard_at(&node) >= heard);

    // Another address is another stream, which knows nothing of the last.
    row.fact_address = Some(stage.other_address());
    stage.facts().watch(std::slice::from_ref(&row));
    shows(stage.facts(), &node, "moved", &unheard(&node, false)).await;
    stage.says(node.instance_uid, busy, true).await;
    shows(stage.facts(), &node, "moved", &says(&node, &sandbox, busy)).await;

    // So is another incarnation, and the last one is not followed any more.
    let mut next = row.clone();
    next.instance.instance_uid = next_incarnation(node.instance_uid);
    let after = NodeIdentity::of(&next);
    stage.facts().watch(std::slice::from_ref(&next));
    shows(stage.facts(), &after, "restarted", &unheard(&after, false)).await;
    assert_eq!(stage.facts().heard_at(&node), None);
    assert_eq!(stage.probe(&node, within).await, Probe::NoStream);
    stage.says(after.instance_uid, busy, true).await;
    shows(
        stage.facts(),
        &after,
        "restarted",
        &says(&after, &sandbox, busy),
    )
    .await;

    stage.facts().release();
    shows(stage.facts(), &after, "released", &NOTHING).await;
    assert_eq!(stage.probe(&after, within).await, Probe::NoStream);
}

/// The incarnation after `uid`: the same but for its last byte, which is one more.
fn next_incarnation(uid: Uuid) -> Uuid {
    let mut bytes = *uid.as_bytes();
    bytes[15] = bytes[15].wrapping_add(1);
    Uuid::from_bytes(bytes)
}

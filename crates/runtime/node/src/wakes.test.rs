use std::time::{Duration, Instant};

use agentrun_node_store::NodeState;

use super::*;
use crate::settings::LaneBounds;
use crate::subsystems::{KeptLink, NetLink, ResumeReply};
use crate::testing::{FakeNode, mutation};
use crate::{PauseRequest, StartOptions};

/// A node whose start lane has one place.
fn node() -> FakeNode {
    FakeNode::with(Default::default(), |settings| {
        settings.lanes = LaneBounds {
            starts: 1,
            ..settings.lanes
        };
    })
}

fn pause(node: &FakeNode, id: SandboxId) -> ExecutionId {
    let request = PauseRequest {
        mutation: mutation(),
        filesystem_only: false,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    };
    node.engine().pause(id, request).unwrap();
    node.engine().get(id).unwrap().execution_id().unwrap()
}

fn ask_of(ask: u64, sandbox: SandboxId, paused: ExecutionId) -> wire::Resume {
    wire::Resume {
        ask,
        sandbox_id: sandbox.to_string(),
        paused_tenancy: 1,
        paused_execution_id: paused.uuid().as_bytes().to_vec(),
    }
}

/// The answers of the asks that `link` was sent, once there are `count` of them.
async fn answers(link: &KeptLink, count: usize) -> Vec<(u64, Outcome)> {
    let until = Instant::now() + Duration::from_secs(20);
    let mut answered = Vec::new();
    while answered.len() < count {
        assert!(Instant::now() < until, "{} of {count}", answered.len());
        for message in link.take() {
            let Some(wire::to_net::Message::Resumed(resumed)) = message.message else {
                panic!("{message:?}");
            };
            answered.push((resumed.ask, resumed.outcome.unwrap()));
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    answered
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_burst_of_wakes_waits_for_the_start_lane_and_is_refused_past_its_bound() {
    let node = node();
    let link = Arc::new(KeptLink::default());
    let wakes = answer_wakes(node.engine().clone(), tokio::runtime::Handle::current());
    let asks: Vec<wire::Resume> = (0..WAKES_FOR_A_PLACE as u64 + 2)
        .map(|ask| {
            let id = node.create();
            ask_of(ask, id, pause(&node, id))
        })
        .collect();
    // A start holds the only place.
    let (release, held) = std::sync::mpsc::channel::<()>();
    let engine = node.engine().clone();
    let start = tokio::spawn(async move {
        engine
            .lanes()
            .run(LaneKind::Starts, move || held.recv())
            .await
    });
    while node.engine().lanes().lane(LaneKind::Starts).busy() == 0 {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    for ask in &asks {
        let link: Arc<dyn NetLink> = Arc::clone(&link) as _;
        wakes(
            ask.clone(),
            ResumeReply::new(Arc::downgrade(&link), ask.ask),
        );
    }
    for (ask, outcome) in answers(&link, 2).await {
        assert!(ask >= WAKES_FOR_A_PLACE as u64, "{ask}");
        let Outcome::Refused(refused) = outcome else {
            panic!("{outcome:?}");
        };
        assert!(!refused.explicit_resume_required);
        let after = refused.retry_after_ms.unwrap();
        assert!((1_000..=10_000).contains(&after), "{after}");
    }
    release.send(()).unwrap();
    start.await.unwrap().unwrap().unwrap();
    for (ask, outcome) in answers(&link, WAKES_FOR_A_PLACE).await {
        assert!(matches!(outcome, Outcome::Resumed(_)), "{ask}: {outcome:?}");
    }
    // Those that were refused ask again.
    let link_again: Arc<dyn NetLink> = Arc::clone(&link) as _;
    for ask in &asks[WAKES_FOR_A_PLACE..] {
        wakes(
            ask.clone(),
            ResumeReply::new(Arc::downgrade(&link_again), ask.ask),
        );
    }
    for (ask, outcome) in answers(&link, 2).await {
        assert!(matches!(outcome, Outcome::Resumed(_)), "{ask}: {outcome:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_answer_says_what_the_request_can_do() {
    let node = node();
    let link = Arc::new(KeptLink::default());
    let wakes = answer_wakes(node.engine().clone(), tokio::runtime::Handle::current());
    let ask = async |ask: wire::Resume| {
        let to: Arc<dyn NetLink> = Arc::clone(&link) as _;
        wakes(ask, ResumeReply::new(Arc::downgrade(&to), 7));
        answers(&link, 1).await.remove(0)
    };

    // Its owner keeps it asleep.
    let id = crate::testing::sandbox();
    let mut request = node.boot_request(id);
    request.lifecycle.auto_resume = false;
    node.engine()
        .create_with_options(request, StartOptions::default())
        .unwrap();
    let paused = pause(&node, id);
    let (_, asleep) = ask(ask_of(7, id, paused)).await;
    let Outcome::Refused(asleep) = asleep else {
        panic!("{asleep:?}");
    };
    assert!(asleep.explicit_resume_required);
    assert_eq!(node.engine().get(id).unwrap().state(), NodeState::Paused);

    // Somebody resumed it: the request goes to the run there is.
    node.engine().resume(id, mutation()).unwrap();
    let runs = node.engine().get(id).unwrap().execution_id().unwrap();
    let (_, there) = ask(ask_of(7, id, paused)).await;
    let Outcome::Resumed(there) = there else {
        panic!("{there:?}");
    };
    assert_eq!(there.execution_id, runs.uuid().as_bytes());

    // Asks that name nothing.
    for broken in [
        wire::Resume::default(),
        wire::Resume {
            sandbox_id: id.to_string(),
            ..wire::Resume::default()
        },
    ] {
        let (_, refused) = ask(broken).await;
        assert!(matches!(refused, Outcome::Refused(_)), "{refused:?}");
    }
}

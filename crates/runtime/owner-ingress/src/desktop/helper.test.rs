#![allow(clippy::unwrap_used, clippy::expect_used)]

use tokio::io::duplex;

use super::*;
use crate::support::{Play, Programs};

const DONE: &str = r#"{"answer":"done"}"#;

fn focus() -> AccessibilityRequest {
    serde_json::from_str(
        r#"{"operation":"focus","element":{"application":7,"indexes":[0],"role":"AXButton"}}"#,
    )
    .unwrap()
}

fn tree() -> AccessibilityRequest {
    AccessibilityRequest::Tree {
        application: None,
        depth: 3,
        elements: 10,
    }
}

async fn asked(request: &AccessibilityRequest, play: Play) -> Result<Vec<u8>, Unanswered> {
    let guest = Programs::playing([play]);
    let (host, side) = duplex(64 << 10);
    tokio::spawn(Arc::clone(&guest).serve(side));
    let answer = ask(host, request, Instant::now() + REQUEST_TIMEOUT).await;
    if let Some((words, input)) = guest.asked.lock().first() {
        assert_eq!(words, &[MACOS_HELPER_PATH]);
        let read = HelperRequest::decode(agentrun_desktop_protocol::Helper::MacOs, input);
        assert_eq!(read.unwrap(), HelperRequest::MacOs(request.clone()));
    }
    answer
}

#[tokio::test(start_paused = true)]
async fn an_answer_is_the_helper_s_own_and_fits_its_request() {
    let answer = asked(&focus(), Play::answers(DONE)).await;
    assert_eq!(answer.unwrap(), DONE.as_bytes());
    // `done` is no tree, and a broken answer is none at all.
    for (request, output) in [(tree(), DONE), (focus(), "{"), (focus(), "")] {
        let answer = asked(&request, Play::answers(output)).await;
        assert!(matches!(answer, Err(Unanswered::Unknown(_))), "{answer:?}");
    }
}

/// The status, the code and whether the same request may be sent again.
fn told(unanswered: Unanswered, request: &AccessibilityRequest) -> (u16, String, bool) {
    let refusal = unanswered.refusal(request);
    let code = refusal.data_plane_code().unwrap().as_str().to_owned();
    (refusal.status().as_u16(), code, refusal.retryable())
}

#[tokio::test(start_paused = true)]
async fn an_action_that_may_have_been_done_is_never_one_to_repeat() {
    let busy = || Play::ends(75, "", "the application does not answer");
    let refused = || Play::ends(1, "", "the element is another one now");
    let failed = || Play::ends(9, "", "");
    let unavailable = (503, "owner_unavailable".to_owned(), true);
    let unknown = (504, "outcome_unknown".to_owned(), false);
    for (request, play, expected) in [
        // An application that did not answer may have obeyed.
        (tree(), busy(), unavailable.clone()),
        (focus(), busy(), unknown.clone()),
        (tree(), refused(), (409, "guest_refused".to_owned(), false)),
        (focus(), refused(), (409, "guest_refused".to_owned(), false)),
        (focus(), failed(), unknown.clone()),
        (focus(), Play::Stays, unknown.clone()),
        (focus(), Play::Breaks, unknown),
        // The helper never had its request.
        (focus(), Play::NoAnswer, unavailable),
        (
            focus(),
            Play::NotThere,
            (409, "unsupported".to_owned(), false),
        ),
    ] {
        let unanswered = asked(&request, play.clone()).await.unwrap_err();
        assert_eq!(told(unanswered, &request), expected, "{request:?} {play:?}");
    }
    let unanswered = asked(&tree(), Play::Stays).await.unwrap_err();
    assert!(told(unanswered, &tree()).2, "a read may always be repeated");
}

//! further.25-greetings: what a boot ends as when its guest's agent does not greet the node as it
//! should. A late agent and one whose bytes come in pieces are agents all the same. One that
//! answers wrongly ends the start at once, and one that does not answer ends it at the node's
//! bound; neither leaves a VMM.

use std::time::{Duration, Instant};

use crate::ensure;
use crate::guest::Greeting;
use crate::node::{Node, NodeSetup, until};
use crate::runner::Outcome;
use crate::steps::{Ctx, boot_request, code_of, create_running, exec, id_of};

/// How long the node waits for a guest's first answer: the least that its file takes.
const ANSWER: Duration = Duration::from_secs(5);
/// What a busy host may add to it.
const SLACK: Duration = Duration::from_secs(20);

pub fn greetings() -> Outcome {
    crate::real::needs_sim("a real guest's agent greets the node as it should")?;
    let mut setup = NodeSetup::standalone("node-a");
    setup.extra = format!(
        "\n[lifecycle]\nguest_answer_timeout_secs = {}\n",
        ANSWER.as_secs()
    );
    let mut node = Node::new(setup)?;
    node.start()?;
    let greet = |greeting| *node.workload.controls.greeting.lock() = greeting;
    let client = node.client()?;

    let late = Duration::from_millis(1_500);
    for greeting in [Greeting::Late(late), Greeting::InPieces] {
        greet(Some(greeting));
        let asked = Instant::now();
        node.block_on(async {
            let created = create_running(&client).await?;
            ensure!(
                greeting != Greeting::Late(late) || asked.elapsed() >= late,
                "the create answered before its guest's agent did"
            );
            let id = id_of(&created)?;
            let (code, said) = exec(&client, &id, &["/bin/echo", "whole"]).await?;
            ensure!(
                code == 0 && said.trim() == "whole",
                "the command answered {code}: {said}"
            );
            client.delete_sandbox(&id).await.ctx("delete")
        })
        .map_err(|error| format!("{greeting:?}: {error}"))?;
    }

    for (greeting, is_an_answer) in [
        (Greeting::AnotherMajor, true),
        (Greeting::Refusal, true),
        (Greeting::Noise, true),
        (Greeting::Silence, false),
        (Greeting::Half, false),
    ] {
        greet(Some(greeting));
        let asked = Instant::now();
        let answered = node.block_on(client.create_sandbox(&boot_request()?));
        let took = asked.elapsed();
        let Err(error) = answered else {
            return Err(format!("{greeting:?}: the create answered a sandbox"));
        };
        ensure!(
            code_of(&error) == "sandbox_not_ready",
            "{greeting:?}: the create answered {error}"
        );
        ensure!(
            if is_an_answer {
                took < ANSWER
            } else {
                took >= ANSWER && took < ANSWER + SLACK
            },
            "{greeting:?}: the create ended after {took:?}, the node waiting {ANSWER:?} for an answer"
        );
        until(&format!("{greeting:?}: its VMM ends"), SLACK, || {
            node.live_vmms() == 0
        })?;
    }

    // None of them cost the node a start.
    greet(None);
    node.block_on(create_running(&client)).map(|_| ())
}

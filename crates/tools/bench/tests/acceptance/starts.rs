//! further.27-starts-that-fail: what a create answers, and how soon, where its guest or its
//! application fails it: an application that ends before it is ready, one that is never ready, a
//! VMM that dies while the node waits for the application, and a guest that stops before it
//! answers. None of them leaves a VMM.

use std::time::{Duration, Instant};

use serde_json::json;

use crate::ensure;
use crate::node::{Node, NodeSetup, TENANT_TOKEN, until};
use crate::runner::Outcome;
use crate::steps::{Ctx, create_running, id_of};

/// The template whose application ends at once, the one whose is never ready, and the one whose
/// is not ready for longer than the scenario waits.
const ENDS: &str = "ends";
const NEVER: &str = "never";
const WAITS: &str = "waits";
/// How long the node waits for the application of each, and for a guest's first answer.
const NEVER_READY: Duration = Duration::from_secs(5);
const READY_LATE: Duration = Duration::from_secs(90);
const ANSWER: Duration = Duration::from_secs(5);
/// How long after its VMM is seen a guest boots and does not answer yet: the VMM has done what it was
/// asked within some tens of milliseconds, and a guest's first answer takes most of a second.
const BOOTS: Duration = Duration::from_millis(250);
/// What a start takes beside what it waits for.
const SLACK: Duration = Duration::from_secs(30);

fn template(name: &str, script: &str, wait: Duration) -> Result<String, String> {
    Ok(format!(
        r#"
[template.artifacts.{name}]
backend = "{backend}"
remote_rootfs = {{ manifest_path = "{manifest}" }}

[template.artifacts.{name}.start]
argv = ["/bin/sh", "-c", {script:?}]
env = {{}}
readiness = {{ probe = {{ kind = "exec", argv = ["false"] }}, period_ms = 200, timeout_secs = {wait} }}
"#,
        backend = crate::real::backend().node_file_name(),
        manifest = crate::real::kit()?.root_manifest.display(),
        wait = wait.as_secs(),
    ))
}

/// What the node's VMM meets while a create waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Meets {
    Nothing,
    /// The VMM is killed once the application runs.
    Death,
    /// The VMM stands still once the guest boots, before the guest answers.
    Standstill,
}

pub fn starts_that_fail() -> Outcome {
    crate::real::needs_real("an application, a kernel and a VMM fail the start")?;
    let mut setup = NodeSetup::standalone("node-a");
    let sleeps = "exec sleep 2147483647";
    setup.extra = [
        format!(
            "\n[lifecycle]\nguest_answer_timeout_secs = {}\n",
            ANSWER.as_secs()
        ),
        template(ENDS, "echo lost >&2; exit 3", READY_LATE)?,
        template(NEVER, sleeps, NEVER_READY)?,
        template(WAITS, sleeps, READY_LATE)?,
    ]
    .concat();
    let mut node = Node::new(setup)?;
    node.start()?;
    let client = node.client()?;
    for (name, meets, code, least) in [
        (ENDS, Meets::Nothing, "invalid_request", Duration::ZERO),
        (NEVER, Meets::Nothing, "invalid_request", NEVER_READY),
        (WAITS, Meets::Death, "capacity_unavailable", Duration::ZERO),
        (WAITS, Meets::Standstill, "sandbox_not_ready", ANSWER),
    ] {
        let what = format!("{name}, {meets:?}");
        let request = json!({"source": {"kind": "boot", "template": name}});
        let (api, asked) = (node.api, Instant::now());
        // One call: a client asks again where it may.
        let waiting = std::thread::spawn(move || {
            let path = "/v1/sandboxes";
            crate::raw::call_within(
                api,
                "POST",
                path,
                TENANT_TOKEN,
                &[],
                Some(&request),
                READY_LATE,
            )
        });
        if meets != Meets::Nothing {
            let mut vmm = None;
            until(&format!("{what}: its VMM runs"), SLACK, || {
                vmm = node.host.live().first().copied();
                vmm.is_some()
            })?;
            let vmm = vmm.ok_or("no VMM")?;
            match meets {
                Meets::Standstill => {
                    std::thread::sleep(BOOTS);
                    node.host.stop_vmm(vmm);
                }
                _ => {
                    std::thread::sleep(Duration::from_secs(4));
                    ensure!(node.host.crash(vmm), "{what}: no VMM to kill");
                }
            }
        }
        let answered = waiting.join().map_err(|_| "the create's call ended")??;
        let took = asked.elapsed();
        println!(
            "  {what}: {} after {:.1} s",
            answered.code(),
            took.as_secs_f64()
        );
        ensure!(
            answered.code() == code,
            "{what}: the create answered {} {}",
            answered.status,
            answered.body
        );
        ensure!(
            took >= least && took < least + SLACK,
            "{what}: it answered after {took:?}"
        );
        until(&format!("{what}: its VMM ends"), SLACK, || {
            node.live_vmms() == 0
        })?;
    }
    // None of them cost the node a start.
    node.block_on(async {
        let id = id_of(&create_running(&client).await?)?;
        client.delete_sandbox(&id).await.ctx("delete")?;
        Ok::<_, String>(())
    })
}

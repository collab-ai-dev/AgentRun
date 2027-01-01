//! The work a guest does, each piece run through its agent and timed on the host.

use std::time::{Duration, Instant};

use agentrun_agent_link::{GuestSession, ProcessEvent};
use agentrun_bench::levels::error::{NodeSnafu, Result, TimeoutSnafu};
use agentrun_guest_wire::IdempotencyKey;
use agentrun_guest_wire::operations::{ExecRequest, OutputStream};
use snafu::ensure;

/// The longest that one piece of work may take: a guest under shadow paging is slower, and not by
/// minutes.
const BOUND: Duration = Duration::from_secs(300);

/// One piece of work.
#[derive(Clone, Debug)]
pub(crate) struct Workload {
    pub(crate) name: &'static str,
    argv: Vec<String>,
    /// Run after each run, untimed: it removes what the run made.
    cleanup: Option<Vec<String>>,
}

fn words(argv: &[&str]) -> Vec<String> {
    argv.iter().map(|word| (*word).to_owned()).collect()
}

/// The work of one round, in its order.
pub(crate) fn workloads(tmpfs_mib: u64) -> Vec<Workload> {
    let shell = |script: &str| words(&["/bin/sh", "-ec", script]);
    vec![
        // One process: the floor under the others.
        Workload {
            name: "exec",
            argv: words(&["/bin/true"]),
            cleanup: None,
        },
        // Many short processes, as a build or a test run starts them: page table work.
        Workload {
            name: "fork_exec_1000",
            argv: shell("i=0; while [ $i -lt 1000 ]; do /bin/true; i=$((i + 1)); done"),
            cleanup: None,
        },
        // Memory that the guest touches: under shadow paging the first touch of each page faults.
        Workload {
            name: "tmpfs_write",
            argv: shell(&format!(
                "/bin/dd if=/dev/zero of=/tmp/kvm-guest bs=1M count={tmpfs_mib} status=none"
            )),
            cleanup: Some(words(&["/bin/rm", "-f", "/tmp/kvm-guest"])),
        },
        // System calls alone.
        Workload {
            name: "syscalls_2m",
            argv: words(&[
                "/bin/dd",
                "if=/dev/zero",
                "of=/dev/null",
                "bs=1",
                "count=2000000",
                "status=none",
            ]),
            cleanup: None,
        },
        // An install: processes that each make a directory and a file on the guest's disk.
        Workload {
            name: "files_1000",
            argv: shell(
                "d=/kvm-guest; /bin/mkdir $d; i=0; while [ $i -lt 1000 ]; do /bin/mkdir $d/$i; \
                 /bin/dd if=/dev/zero of=$d/$i/f bs=16k count=1 status=none; i=$((i + 1)); done; \
                 /bin/sync",
            ),
            cleanup: Some(words(&["/bin/rm", "-rf", "/kvm-guest"])),
        },
    ]
}

/// Runs a workload once: the time from its request to the agent's report of its end.
pub(crate) async fn run(session: &GuestSession, workload: &Workload) -> Result<Duration> {
    let (took, _) = exec(session, workload.name, &workload.argv).await?;
    if let Some(cleanup) = &workload.cleanup {
        exec(session, "the clean-up of a workload", cleanup).await?;
    }
    Ok(took)
}

/// What the guest's kernel says of itself: its command line, then `<name>: <state>` for each
/// vulnerability of the CPU that it knows. Only builtins of the shell are used, for a root without
/// `cat`.
pub(crate) async fn kernel(session: &GuestSession) -> Result<Vec<String>> {
    const SCRIPT: &str = "read -r line < /proc/cmdline; echo \"$line\"; \
        for f in /sys/devices/system/cpu/vulnerabilities/*; do \
        read -r state < \"$f\"; echo \"${f##*/}: $state\"; done";
    let argv = words(&["/bin/sh", "-ec", SCRIPT]);
    let (_, output) = exec(session, "the guest's word on its kernel", &argv).await?;
    Ok(output.lines().map(str::to_owned).collect())
}

/// Runs `argv`, which must end with 0: how long it took, and its standard output.
async fn exec(session: &GuestSession, what: &str, argv: &[String]) -> Result<(Duration, String)> {
    let failed = |reason: String| {
        NodeSnafu {
            what: what.to_owned(),
            reason,
        }
        .build()
    };
    let request = ExecRequest {
        argv: argv.to_vec(),
        cwd: None,
        env: Some([("PATH".to_owned(), "/usr/bin:/bin".to_owned())].into()),
        run_as: None,
        confinement: None,
        name: None,
        supervision: None,
        whole_tree: None,
        oom_score_adj: None,
        output_window: None,
    };
    let start = Instant::now();
    let deadline = tokio::time::Instant::now() + BOUND;
    let (_, stream) = session
        .execute(key()?, request, deadline)
        .await
        .map_err(|error| failed(error.to_string()))?;
    let mut stream = stream.ok_or_else(|| failed("another start has its key".to_owned()))?;
    let (mut output, mut complaints) = (Vec::new(), Vec::new());
    loop {
        let event = tokio::time::timeout_at(deadline, stream.next())
            .await
            .map_err(|_| {
                TimeoutSnafu {
                    what: what.to_owned(),
                    secs: BOUND.as_secs(),
                }
                .build()
            })?;
        match event {
            Some(ProcessEvent::Output { stream, data, .. }) => match stream {
                OutputStream::Stdout => output.extend_from_slice(&data),
                _ => complaints.extend_from_slice(&data),
            },
            Some(ProcessEvent::Exit(result)) => {
                let took = start.elapsed();
                ensure!(
                    result.exit_code == 0,
                    NodeSnafu {
                        what: what.to_owned(),
                        reason: format!(
                            "ended with {}: {}",
                            result.exit_code,
                            String::from_utf8_lossy(&complaints)
                        ),
                    }
                );
                return Ok((took, String::from_utf8_lossy(&output).into_owned()));
            }
            Some(_) => {}
            None => return Err(failed("its stream ended before it did".to_owned())),
        }
    }
}

/// A key of its own for each request.
pub(crate) fn key() -> Result<IdempotencyKey> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    IdempotencyKey::try_from(format!("kvm-guest-{next}")).map_err(|error| {
        NodeSnafu {
            what: "a request's key".to_owned(),
            reason: error.to_string(),
        }
        .build()
    })
}

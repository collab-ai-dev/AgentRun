//! `agentrun-agent`: PID 1 of every Linux guest, the agent core over the Linux platform.
//!
//! | Mode | What it does |
//! |---|---|
//! | (none) | The agent: its start, then the wire on vsock port 1024 and forwards on 1025 |
//! | `--wire-version` | Prints the wire version line the binary carries |
//! | `--net-init` | The network init the guest's init runs before the agent |
//! | `--tenant-init` | A sentry guest's preparation of the tenant's tree, before the network init |
//! | `--env-exec [--set NAME=VALUE]... -- COMMAND [ARG...]` | Runs a command in the sandbox's default environment |
//! | `--android-init` | Starts Android's init in its own namespaces |
//! | `--android-ready [--for-ms N]` | Android's readiness: 0 ready, 1 not yet, 2 never, 3 failed |
//! | `--android-serving` | Whether a booted Android has its services: 0 yes, 1 one is missing, 2 no Android, 3 failed |
//! | `--android-exec -- PROGRAM [ARG...]` | Runs a program in Android's namespaces and environment |
//!
//! The agent is exempt from the workspace's allocator rule: it links the system allocator.

#![forbid(unsafe_code)]

use std::process::ExitCode;

use agentrun_linux_agent::{WIRE_VERSION_LINE, agent, android, env_exec, log, net_init, tenant};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest = args.get(1..).unwrap_or_default();
    match args.first().map(String::as_str) {
        Some("--wire-version") => {
            println!("{WIRE_VERSION_LINE}");
            ExitCode::SUCCESS
        }
        Some("--net-init") => report(net_init(), "the network init failed"),
        Some("--tenant-init") => report(tenant::run(), "the tenant init failed"),
        #[cfg(target_os = "linux")]
        Some("--userns-child") => ExitCode::from(tenant::hold_user_namespace()),
        Some("--env-exec") => ExitCode::from(env_exec::run(rest)),
        Some("--android-init") => ExitCode::from(android::init()),
        Some("--android-ready") => ExitCode::from(android::ready(rest)),
        Some("--android-serving") => ExitCode::from(android::serving(rest)),
        Some("--android-exec") => ExitCode::from(android::exec(rest)),
        None => report(agent(), "the agent cannot start"),
        Some(_) => {
            log::line(&format!("no mode `{}`", args.join(" ")));
            ExitCode::from(2)
        }
    }
}

fn report(result: Result<(), agentrun_linux_agent::error::Error>, what: &str) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            log::line(&format!("{what}: {error}"));
            ExitCode::FAILURE
        }
    }
}

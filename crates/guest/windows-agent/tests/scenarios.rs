//! The list of wire scenarios that every guest agent keeps, over the service's own server.

#![allow(clippy::unwrap_used, clippy::expect_used)]
// The stand-in platform runs on Unix paths.
#![cfg(unix)]

mod support;

use agentrun_windows_agent::{Bounds, Port};
use agentrun_wire_scenarios::{Commands, Retention, Stream, System, run};
use support::{agent, bootstrap, connect};

#[test]
fn the_service_keeps_the_wire_scenarios() {
    let agent = agent();
    bootstrap(&agent);
    let dir = tempfile::tempdir().unwrap();
    let system = System {
        commands: Commands::Unix,
        directory: dir.path().to_str().unwrap().to_string(),
    };
    let retention = Retention {
        executions: Bounds::DEFAULT.exited_kept,
        uploads: Bounds::DEFAULT.upload_records,
    };
    let mut open = || Ok(Box::new(connect(&agent, Port::Agent).stream) as Box<dyn Stream>);
    run(&mut open, &system, retention).unwrap();
}

use agentrun_identity::{OperationId, SandboxId, Uuid};
use agentrun_scheduling::{AdmissionGeneration, NodeKey};
use parking_lot::Mutex;

use super::*;
use crate::testkit;

#[derive(Default)]
struct Log(Mutex<Vec<(NodeKey, OperationId, SandboxId)>>);

impl Strays for Log {
    fn stray(&self, node: &NodeKey, operation: OperationId, sandbox: SandboxId) {
        self.0.lock().push((node.clone(), operation, sandbox));
    }
}

fn node(n: usize) -> agentrun_scheduling::NodeKey {
    testkit::key(&format!("node-{n}"), 1)
}

fn sandbox(n: u128) -> SandboxId {
    let tag = agentrun_identity::NodeTag::parse("node0001").unwrap();
    SandboxId::new(testkit::tenant(0), n, tag)
}

fn placed(born: Born) -> Placed {
    Placed {
        operation: OperationId::from_uuid(Uuid::from_bytes([1; 16])),
        node: node(0),
        sandbox: sandbox(7),
        record: Vec::new(),
        generation: AdmissionGeneration::FIRST,
        born,
    }
}

fn delivered(born: Born, log: &Arc<Log>) -> Delivered {
    Delivered::new(placed(born), Some(Arc::clone(log) as Arc<dyn Strays>))
}

#[test]
fn a_sandbox_nobody_accepts_is_a_stray_once() {
    for born in [Born::Attempt, Born::Stock] {
        let log = Arc::new(Log::default());
        drop(delivered(born, &log));
        let Placed {
            node,
            operation,
            sandbox,
            ..
        } = placed(born);
        assert_eq!(*log.0.lock(), [(node, operation, sandbox)]);
        delivered(born, &log).accept();
        assert_eq!(log.0.lock().len(), 1);
    }
}

#[test]
fn stock_built_for_later_takes_needs_no_caller() {
    let log = Arc::new(Log::default());
    drop(delivered(Born::Build, &log));
    assert!(log.0.lock().is_empty());
}

#[test]
fn a_value_sent_and_never_read_is_a_stray() {
    let lost = PLACEMENT_METRICS.undelivered_total.get(());
    let log = Arc::new(Log::default());
    let (sender, receiver) = tokio::sync::oneshot::channel();
    sender.send(delivered(Born::Attempt, &log)).unwrap();
    assert!(log.0.lock().is_empty());
    drop(receiver);
    assert_eq!(log.0.lock().len(), 1);
    // The caller left before the answer was sent.
    let (sender, receiver) = tokio::sync::oneshot::channel();
    drop(receiver);
    drop(sender.send(delivered(Born::Attempt, &log)));
    assert_eq!(log.0.lock().len(), 2);
    assert!(PLACEMENT_METRICS.undelivered_total.get(()) >= lost + 2);
}

//! A kernel the native network's tests drive: it records every TAP and transaction, and fails
//! the steps a test asks it to.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::os::fd::OwnedFd;
use std::sync::Arc;

use agentrun_error::BoxError;
use agentrun_identity::NodeId;
use agentrun_net::nft::model::Transaction;
use agentrun_net::{IfName, SweepPass};
use agentrun_node_config::NodeConfiguration;
use parking_lot::Mutex;

use super::NativeSettings;
use super::kernel::{HubKernel, SlotQueue};

/// What the fake kernel holds and was asked.
#[derive(Debug, Default)]
pub(crate) struct KernelState {
    /// The TAPs in the hub.
    pub taps: BTreeSet<String>,
    /// Every TAP ever made.
    pub made: usize,
    /// Every hub transaction, by what it was.
    pub hub: Vec<&'static str>,
    /// Every root transaction, by what it was.
    pub root: Vec<&'static str>,
    /// Every sweep pass's generation count.
    pub sweeps: Vec<usize>,
    /// Fail the next TAP builds.
    pub fail_taps: usize,
    /// Fail hub transactions of this kind.
    pub fail_hub: Option<&'static str>,
    /// Fail sweeps.
    pub fail_sweep: bool,
    next_index: u32,
}

/// A kernel that records.
#[derive(Debug, Default, Clone)]
pub(crate) struct FakeKernel {
    pub state: Arc<Mutex<KernelState>>,
}

#[derive(Debug)]
struct FakeQueue {
    name: String,
    index: u32,
    state: Arc<Mutex<KernelState>>,
}

fn descriptor() -> Result<OwnedFd, BoxError> {
    Ok(OwnedFd::from(tempfile::tempfile().unwrap()))
}

impl SlotQueue for FakeQueue {
    fn index(&self) -> u32 {
        self.index
    }

    fn lend(&self) -> Result<OwnedFd, BoxError> {
        descriptor()
    }

    fn reset(&self) -> Result<(), BoxError> {
        Ok(())
    }

    fn destroy(self: Box<Self>) -> Result<(), BoxError> {
        self.state.lock().taps.remove(&self.name);
        Ok(())
    }
}

fn refused(what: &str) -> BoxError {
    BoxError::new(crate::DaemonError::refused(what.to_owned()))
}

impl FakeKernel {
    fn queue(&self, name: &IfName) -> Box<dyn SlotQueue> {
        let mut state = self.state.lock();
        state.next_index += 1;
        Box::new(FakeQueue {
            name: name.as_str().to_owned(),
            index: state.next_index,
            state: Arc::clone(&self.state),
        })
    }
}

impl HubKernel for FakeKernel {
    fn make_tap(&self, name: &IfName, _mtu: u32) -> Result<Box<dyn SlotQueue>, BoxError> {
        {
            let mut state = self.state.lock();
            if state.fail_taps > 0 {
                state.fail_taps -= 1;
                return Err(refused("no TAP"));
            }
            if !state.taps.insert(name.as_str().to_owned()) {
                return Err(refused("a link already has the TAP's name"));
            }
            state.made += 1;
        }
        Ok(self.queue(name))
    }

    fn attach_tap(&self, name: &IfName) -> Result<Box<dyn SlotQueue>, BoxError> {
        if !self.state.lock().taps.contains(name.as_str()) {
            return Err(refused("no such TAP"));
        }
        Ok(self.queue(name))
    }

    fn hub(&self, _transaction: &Transaction, what: &'static str) -> Result<(), BoxError> {
        let mut state = self.state.lock();
        if state.fail_hub == Some(what) {
            return Err(refused(what));
        }
        state.hub.push(what);
        Ok(())
    }

    fn root(&self, _transaction: &Transaction, what: &'static str) -> Result<(), BoxError> {
        self.state.lock().root.push(what);
        Ok(())
    }

    fn sweep(&self, pass: &SweepPass) -> Result<(), BoxError> {
        let mut state = self.state.lock();
        if state.fail_sweep {
            return Err(refused("the sweep"));
        }
        state.sweeps.push(pass.generations().len());
        Ok(())
    }

    fn hub_namespace(&self) -> Result<OwnedFd, BoxError> {
        descriptor()
    }
}

/// A native node file's settings over `root`, its stock `low`..`high` with `inline` permits.
pub(crate) fn settings(root: &std::path::Path, low: u32, high: u32, inline: u32) -> NativeSettings {
    let mut configuration = NodeConfiguration::default();
    configuration.node.system_dir = root.join("system");
    configuration.node.run_dir = root.join("run");
    configuration.network.native.enabled = true;
    configuration.network.native.net_uid = Some(990);
    configuration.pool.slot.low_watermark = low;
    configuration.pool.slot.high_watermark = high;
    configuration.pool.slot.refill_workers = 2;
    configuration.pool.slot.inline_builds = inline;
    configuration.admission.max_network_slots = 64;
    std::fs::create_dir_all(&configuration.node.system_dir).unwrap();
    NativeSettings::of(
        &configuration,
        NodeId::parse("node1").unwrap(),
        (0x8000_0000, 0x8000_0000),
    )
    .unwrap()
}

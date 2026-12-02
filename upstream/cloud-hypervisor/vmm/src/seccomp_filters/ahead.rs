// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! `PUT vmm.threads-ahead`: start the threads every guest has before the
//! guest exists, each under its kind's seccomp filter.
//!
//! The body counts the threads of each kind (`vcpus`, `block`, `net`,
//! `net_ctl`, `vsock`, `rng`, `balloon`); a missing kind is 0, an unknown
//! field or a descriptor answers 400, and a VMM with a VM answers 500. Each
//! thread installs its kind's filter over the VMM thread's, which it
//! inherits, and waits; the request answers once every thread waits, and
//! fails where a filter does not install. Every thread keeps upstream's
//! filter for its kind: a thread with only the VMM thread's filter would
//! widen each thread's calls.

use std::fs::File;

use anyhow::{Context, anyhow};
use serde::Deserialize;
use virtio_devices::seccomp_filters::{
    Thread as DeviceThread, get_seccomp_filter as device_filter,
};
use virtio_devices::threads_ahead::{self, Kind};

use super::{Thread, get_seccomp_filter};
use crate::api::http::carried::{Accepted, Refused, descriptors, json_body};
use crate::{VmOwnership, Vmm};

/// The most threads of one kind a request starts.
const MOST: u32 = 256;

/// The threads of each kind to start.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct ThreadsAhead {
    pub(crate) vcpus: u32,
    pub(crate) block: u32,
    pub(crate) net: u32,
    pub(crate) net_ctl: u32,
    pub(crate) vsock: u32,
    pub(crate) rng: u32,
    pub(crate) balloon: u32,
}

impl ThreadsAhead {
    fn kinds(&self) -> [(Kind, u32); 7] {
        [
            (Kind::Vcpu, self.vcpus),
            (Kind::Block, self.block),
            (Kind::Net, self.net),
            (Kind::NetCtl, self.net_ctl),
            (Kind::Vsock, self.vsock),
            (Kind::Rng, self.rng),
            (Kind::Balloon, self.balloon),
        ]
    }
}

fn device_thread(kind: Kind) -> Option<DeviceThread> {
    match kind {
        Kind::Vcpu => None,
        Kind::Block => Some(DeviceThread::VirtioBlock),
        Kind::Net => Some(DeviceThread::VirtioNet),
        Kind::NetCtl => Some(DeviceThread::VirtioNetCtl),
        Kind::Vsock => Some(DeviceThread::VirtioVsock),
        Kind::Rng => Some(DeviceThread::VirtioRng),
        Kind::Balloon => Some(DeviceThread::VirtioBalloon),
    }
}

fn start(vmm: &Vmm, threads: ThreadsAhead) -> anyhow::Result<()> {
    for (kind, count) in threads.kinds() {
        if count == 0 {
            continue;
        }
        let filter = match device_thread(kind) {
            None => get_seccomp_filter(
                &vmm.seccomp_action,
                Thread::Vcpu,
                Some(vmm.hypervisor.hypervisor_type()),
            )
            .map_err(|e| anyhow!("Error building the vCPU filter: {e:?}"))?,
            Some(thread) => device_filter(&vmm.seccomp_action, thread)
                .map_err(|e| anyhow!("Error building a device filter: {e:?}"))?,
        };
        threads_ahead::start(kind, count, &filter)
            .with_context(|| format!("Error starting {count} {kind:?} threads ahead"))?;
    }
    Ok(())
}

pub(crate) fn accept(body: Option<&[u8]>, files: Vec<File>) -> Result<Accepted, Refused> {
    descriptors(files, 0)?;
    let threads: ThreadsAhead = json_body(body)?;
    if let Some((kind, count)) = threads.kinds().into_iter().find(|(_, n)| *n > MOST) {
        return Err(Refused::new(format!(
            "{count} {kind:?} threads: at most {MOST} a kind"
        )));
    }
    Ok(Accepted::OnVmm(Box::new(move |vmm: &mut Vmm| {
        if !matches!(vmm.vm, VmOwnership::None) {
            return Err(anyhow!("the VMM has a VM"));
        }
        start(vmm, threads).inspect_err(|_| {
            // All or nothing: a VMM that fails here is ended by its manager.
            threads_ahead::end_all();
        })?;
        Ok(None)
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_kind_is_none_and_an_unknown_one_is_refused() {
        let threads: ThreadsAhead = json_body(Some(br#"{"vcpus": 1, "block": 2}"#)).unwrap();
        assert_eq!(
            threads,
            ThreadsAhead {
                vcpus: 1,
                block: 2,
                ..Default::default()
            }
        );
        json_body::<ThreadsAhead>(Some(br#"{"vcpu": 1}"#)).unwrap_err();
        accept(Some(br#"{"net": 100000}"#), Vec::new())
            .err()
            .unwrap();
        let file = File::open("/dev/null").unwrap();
        accept(Some(br#"{"net": 1}"#), vec![file]).err().unwrap();
    }
}

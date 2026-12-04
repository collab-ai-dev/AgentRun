// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A pause that fails after its vCPUs stopped runs the VM again.
//!
//! A pause stops the vCPUs, then captures the clock, pauses the devices and
//! the hypervisor VM. Upstream returned the error of a later step with the
//! vCPUs still stopped and the state still running: a resume then refuses the
//! transition, and the guest stays frozen while its manager reads it as
//! running. A [`RunAgain`] taken once the vCPUs stopped resumes the devices,
//! then the vCPUs, unless the pause disarms it: the pause answers its
//! original error, the state stays running, and the guest sees a stall.

use std::sync::{Arc, Mutex};

use log::{error, warn};
use vm_migration::Pausable;

use crate::cpu::CpuManager;
use crate::device_manager::DeviceManager;

pub(super) struct RunAgain {
    cpu_manager: Arc<Mutex<CpuManager>>,
    device_manager: Arc<Mutex<DeviceManager>>,
    armed: bool,
}

impl RunAgain {
    /// Taken once the vCPUs stopped.
    pub(super) fn new(
        cpu_manager: &Arc<Mutex<CpuManager>>,
        device_manager: &Arc<Mutex<DeviceManager>>,
    ) -> Self {
        RunAgain {
            cpu_manager: Arc::clone(cpu_manager),
            device_manager: Arc::clone(device_manager),
            armed: true,
        }
    }

    /// The pause completed.
    pub(super) fn disarm(mut self) {
        self.armed = false;
    }
}

impl Drop for RunAgain {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        warn!("The pause failed after the vCPUs stopped: running the VM again");
        match self.device_manager.lock() {
            Ok(mut devices) => {
                if let Err(e) = devices.resume() {
                    error!("Error resuming the devices of a failed pause: {e:?}");
                }
            }
            Err(_) => error!("The device manager is poisoned: its devices stay paused"),
        }
        match self.cpu_manager.lock() {
            Ok(mut cpus) => {
                if let Err(e) = cpus.resume() {
                    error!("Error resuming the vCPUs of a failed pause: {e:?}");
                }
            }
            Err(_) => error!("The CPU manager is poisoned: its vCPUs stay paused"),
        }
    }
}

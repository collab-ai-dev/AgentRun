// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The order in which a driver may enable queues and ack features.
//!
//! macOS's virtio drivers enable each queue before they set `FEATURES_OK`.
//! A write of 1 to `queue_enable` therefore enables the queue whatever the
//! device status, and the driver may still ack features until it sets
//! `FEATURES_OK` (or `DRIVER_OK`), queues enabled or not. Nothing reaches the
//! device before `DRIVER_OK`: the device is activated then, with the
//! features acked by that time.

use crate::{DEVICE_DRIVER_OK, DEVICE_FEATURES_OK};

/// Whether the driver may still change the features it acks, given the
/// device status it last wrote.
pub(super) fn features_writable(driver_status: u8) -> bool {
    driver_status & (DEVICE_FEATURES_OK | DEVICE_DRIVER_OK) as u8 == 0
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, Ordering};
    use std::sync::{Arc, Mutex};

    use virtio_queue::{Queue, QueueT};

    use super::super::VirtioPciCommonConfig;
    use super::*;
    use crate::{
        ActivateResult, ActivationContext, DEVICE_ACKNOWLEDGE, DEVICE_DRIVER, VirtioDevice,
    };

    struct Device(u64);

    impl VirtioDevice for Device {
        fn device_type(&self) -> u32 {
            0
        }
        fn queue_max_sizes(&self) -> &[u16] {
            &[16]
        }
        fn activate(&mut self, _context: ActivationContext) -> ActivateResult {
            Ok(())
        }
        fn ack_features(&mut self, value: u64) {
            self.0 |= value;
        }
    }

    fn regs(device: &Arc<Mutex<Device>>) -> VirtioPciCommonConfig {
        VirtioPciCommonConfig {
            device: Arc::clone(device) as Arc<Mutex<dyn VirtioDevice>>,
            driver_status: Arc::new(AtomicU8::new(0)),
            config_generation: Arc::new(AtomicU8::new(0)),
            config_changed: Arc::new(AtomicBool::new(false)),
            device_feature_select: 0,
            driver_feature_select: 0,
            queue_select: 0,
            msix_config: Arc::new(AtomicU16::new(0)),
            msix_queues: Arc::new(Mutex::new(vec![0; 1])),
        }
    }

    fn status(regs: &mut VirtioPciCommonConfig, queues: &mut [Queue], status: u32) {
        regs.write(0x14, &[status as u8], queues);
    }

    #[test]
    fn a_queue_is_enabled_before_features_ok() {
        let device = Arc::new(Mutex::new(Device(0)));
        let mut regs = regs(&device);
        let mut queues = vec![Queue::new(16).unwrap()];
        status(&mut regs, &mut queues, DEVICE_ACKNOWLEDGE | DEVICE_DRIVER);

        // Only a write of 1 enables the queue.
        for value in [0u16, 2, u16::MAX] {
            regs.write(0x1c, &value.to_le_bytes(), &mut queues);
            assert!(!queues[0].ready());
        }
        regs.write(0x1c, &1u16.to_le_bytes(), &mut queues);
        assert!(queues[0].ready());
        let mut enabled = [0u8; 2];
        regs.read(0x1c, &mut enabled, &queues);
        assert_eq!(u16::from_le_bytes(enabled), 1);
    }

    #[test]
    fn features_acked_after_the_enable_count_until_features_ok() {
        let device = Arc::new(Mutex::new(Device(0)));
        let mut regs = regs(&device);
        let mut queues = vec![Queue::new(16).unwrap()];
        let driver = DEVICE_ACKNOWLEDGE | DEVICE_DRIVER;
        status(&mut regs, &mut queues, driver);

        regs.write(0x1c, &1u16.to_le_bytes(), &mut queues);
        regs.write(0x0c, &1u32.to_le_bytes(), &mut queues);
        assert_eq!(device.lock().unwrap().0, 1);

        // Fixed from FEATURES_OK on, and while the device runs.
        status(&mut regs, &mut queues, driver | DEVICE_FEATURES_OK);
        regs.write(0x0c, &2u32.to_le_bytes(), &mut queues);
        status(
            &mut regs,
            &mut queues,
            driver | DEVICE_FEATURES_OK | DEVICE_DRIVER_OK,
        );
        regs.write(0x0c, &4u32.to_le_bytes(), &mut queues);
        status(&mut regs, &mut queues, driver | DEVICE_DRIVER_OK);
        regs.write(0x0c, &8u32.to_le_bytes(), &mut queues);
        assert_eq!(device.lock().unwrap().0, 1);
        assert_eq!(
            regs.driver_status.load(Ordering::Acquire),
            (driver | DEVICE_DRIVER_OK) as u8
        );
    }

    #[test]
    fn the_rule() {
        assert!(features_writable(0));
        assert!(features_writable(
            (DEVICE_ACKNOWLEDGE | DEVICE_DRIVER) as u8
        ));
        assert!(!features_writable(DEVICE_FEATURES_OK as u8));
        assert!(!features_writable(DEVICE_DRIVER_OK as u8));
    }
}

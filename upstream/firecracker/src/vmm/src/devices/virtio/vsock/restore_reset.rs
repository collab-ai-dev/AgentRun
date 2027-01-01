// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! The transport reset of a restored guest.
//!
//! A snapshot does not reset the connections of the VM it is taken from: neither side of them
//! changed, and a VM that runs on after its snapshot keeps them. The guest of a restored VM gets
//! the reset instead, when its device is activated again, before its vCPUs run: its peers are
//! gone.

use std::fmt::Debug;

use super::{Vsock, VsockBackend};
use crate::logger::error;

impl<B> Vsock<B>
where
    B: VsockBackend + Debug,
{
    /// At restore: a device the snapshot saved activated gets a reset at its activation, unless a
    /// reset it was sent still awaits the guest's acknowledgement (the snapshot keeps that event,
    /// and the guest gets no second one).
    pub(crate) fn arm_reset_on_activate(&mut self, activated: bool) {
        self.reset_on_activate = activated && !self.pending_event_ack;
    }

    /// At activation: sends the reset a restore armed. A failure is logged.
    pub(crate) fn send_reset_on_activate(&mut self) {
        if std::mem::take(&mut self.reset_on_activate)
            && let Err(err) = self.send_transport_reset_event()
        {
            error!("Failed to send the transport reset of a restored vsock device: {err:?}");
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::devices::virtio::device::VirtioDevice;
    use crate::devices::virtio::queue::VIRTQ_DESC_F_WRITE;
    use crate::devices::virtio::vsock::device::EVQ_INDEX;
    use crate::devices::virtio::vsock::test_utils::{EventHandlerContext, TestContext};

    fn publish_evq_descriptor(ctx: &mut EventHandlerContext<'_>) {
        ctx.guest_evvq.dtable[0].set(0x0040_2000, 4, VIRTQ_DESC_F_WRITE, 0);
        ctx.guest_evvq.avail.ring[0].set(0);
        ctx.guest_evvq.avail.idx.set(1);
        ctx.device.queues[EVQ_INDEX] = ctx.guest_evvq.create_queue();
    }

    /// A device that was saved before the guest activated it again owes no reset, and still waits
    /// for the answer to the one it sent.
    #[test]
    fn test_an_inactive_device_with_an_unanswered_reset_sends_none() {
        let test_ctx = TestContext::new();
        let mut ctx = test_ctx.create_event_handler_context();
        ctx.device.pending_event_ack = true;
        ctx.device.arm_reset_on_activate(false);
        publish_evq_descriptor(&mut ctx);
        ctx.mock_activate(test_ctx.mem.clone(), test_ctx.interrupt.clone());
        assert_eq!(ctx.guest_evvq.used.idx.get(), 0);
        assert!(ctx.device.pending_event_ack);
    }

    #[test]
    fn test_save_sends_no_reset() {
        let test_ctx = TestContext::new();
        let mut ctx = test_ctx.create_event_handler_context();
        ctx.mock_activate(test_ctx.mem.clone(), test_ctx.interrupt.clone());
        publish_evq_descriptor(&mut ctx);

        ctx.device.prepare_save();

        assert!(!ctx.device.pending_event_ack);
        assert_eq!(ctx.guest_evvq.used.idx.get(), 0);
    }

    #[test]
    fn test_restored_device_resets_at_activation() {
        let test_ctx = TestContext::new();
        let mut ctx = test_ctx.create_event_handler_context();
        publish_evq_descriptor(&mut ctx);
        ctx.device.arm_reset_on_activate(true);
        assert_eq!(ctx.guest_evvq.used.idx.get(), 0);

        ctx.mock_activate(test_ctx.mem.clone(), test_ctx.interrupt.clone());

        assert!(ctx.device.pending_event_ack);
        assert_eq!(ctx.guest_evvq.used.idx.get(), 1);
        assert!(!ctx.device.reset_on_activate);
    }

    #[test]
    fn test_pending_reset_gets_no_second_one() {
        let test_ctx = TestContext::new();
        let mut ctx = test_ctx.create_event_handler_context();
        publish_evq_descriptor(&mut ctx);
        ctx.device.pending_event_ack = true;
        ctx.device.arm_reset_on_activate(true);
        assert!(!ctx.device.reset_on_activate);

        ctx.mock_activate(test_ctx.mem.clone(), test_ctx.interrupt.clone());

        assert_eq!(ctx.guest_evvq.used.idx.get(), 0);
    }

    #[test]
    fn test_device_saved_inactive_gets_no_reset() {
        let mut ctx = TestContext::new();
        ctx.device.arm_reset_on_activate(false);
        assert!(!ctx.device.reset_on_activate);
        assert!(!ctx.device.is_activated());
    }
}

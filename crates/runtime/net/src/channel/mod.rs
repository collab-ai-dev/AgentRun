//! The network channel as the control process holds it: frames with descriptors and the control
//! process's feed. The serving end's discipline is the channel's own
//! (`agentrun_node_channel::net::session`).

pub mod feed;
pub mod frames;

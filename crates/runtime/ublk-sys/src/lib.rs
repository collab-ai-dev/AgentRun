//! The raw ublk interface: the only unsafe code of the devices.
//!
//! - [`abi`]: the structures, command numbers and flags of the kernel's ublk driver, written from
//!   its user API header, each structure laid out as the kernel lays it out (the layout tests run
//!   on every platform) and encoded in the host's byte order: [`UblkControlCommand`],
//!   [`UblkDeviceInfo`], [`UblkParams`], [`UblkIoDescriptor`], [`UblkIoCommand`] and the batch
//!   structures; and what a ring answers ([`ControlCompletion`], [`IoCompletion`]).
//! - Linux only: [`ControlRing`], the control ring that carries every control command in a
//!   128-byte submission; [`IoRing`], a ring thread's ring of fetches and commits;
//!   [`IoDescriptors`], a queue's mapped descriptor array; and the block device's read-ahead
//!   ([`set_read_ahead`], [`read_ahead`]).

#![deny(unsafe_code)]

pub mod abi;
#[cfg(target_os = "linux")]
mod block;
#[cfg(target_os = "linux")]
mod desc;
#[cfg(target_os = "linux")]
mod ring;

pub use abi::{
    ControlCompletion, IoCompletion, UblkBatchIo, UblkControlCommand, UblkDeviceInfo,
    UblkElemHeader, UblkIoCommand, UblkIoDescriptor, UblkParamBasic, UblkParamDevt,
    UblkParamDiscard, UblkParamDmaAlign, UblkParamIntegrity, UblkParamSegment, UblkParamZoned,
    UblkParams,
};
#[cfg(target_os = "linux")]
pub use block::{read_ahead, set_read_ahead};
#[cfg(target_os = "linux")]
pub use desc::IoDescriptors;
#[cfg(target_os = "linux")]
pub use ring::{ControlRing, IoRing};

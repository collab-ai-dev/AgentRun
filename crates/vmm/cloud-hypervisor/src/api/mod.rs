//! Cloud Hypervisor's REST API: HTTP/1.1 on the VMM's Unix socket, under `/api/v1/<endpoint>`.
//!
//! - [`http`]: a request's bytes and the parse of an answer.
//! - [`client`]: one call over the socket, its descriptors lent as `SCM_RIGHTS`, bounded by a
//!   deadline.
//! - [`model`]: every body the driver sends and every answer it reads.
//! - [`endpoint`]: the endpoint names.

pub mod client;
pub mod http;
pub mod model;

pub use client::ApiClient;

/// The endpoint names the driver calls.
pub mod endpoint {
    /// `GET`: the VMM answers; its version and features.
    pub const PING: &str = "vmm.ping";
    /// `PUT`: the stocked VMM makes its KVM VM ahead.
    pub const CREATE_VM_AHEAD: &str = "vmm.create-vm-ahead";
    /// `PUT`: the stocked VMM starts the threads every guest has.
    pub const THREADS_AHEAD: &str = "vmm.threads-ahead";
    /// `PUT`: the VM's configuration.
    pub const CREATE: &str = "vm.create";
    /// `PUT`: boots the created VM.
    pub const BOOT: &str = "vm.boot";
    /// `PUT`: restores a VM from a staged checkpoint.
    pub const RESTORE: &str = "vm.restore";
    /// `PUT`: pauses the vCPUs and the devices.
    pub const PAUSE: &str = "vm.pause";
    /// `PUT`: has a running VM's drives end their requests, then pauses it.
    pub const PAUSE_SETTLED: &str = "vm.pause-settled";
    /// `PUT`: resumes a paused VM.
    pub const RESUME: &str = "vm.resume";
    /// `GET`: the VM's state, configuration and devices.
    pub const INFO: &str = "vm.info";
    /// `PUT`: writes a paused VM's snapshot.
    pub const SNAPSHOT: &str = "vm.snapshot";
    /// `PUT`: seals a drive's writer or switches the drive to a child.
    pub const LOCAL_COW_UPDATE: &str = "vm.local-cow-update";
    /// `PUT`: moves a paused VM's next captures to the dirty log.
    pub const WRITTEN_PAGES: &str = "vm.written-pages";
    /// `PUT`: takes or gives back a memory round.
    pub const MEMORY_ROUND: &str = "vm.memory-round";
    /// `PUT`: lends the `vcpus` child's `cgroup.threads`.
    pub const VCPU_CGROUP: &str = "vm.vcpu-cgroup";
    /// `PUT`: the memory plugged, or the balloon's size.
    pub const RESIZE: &str = "vm.resize";
    /// `PUT`: retunes a device's rate limiter.
    pub const RATE_LIMIT: &str = "vm.rate-limit";
    /// `PUT`: adds a NIC with its TAP queue descriptors.
    pub const ADD_NET: &str = "vm.add-net";
    /// `PUT`: hot-plugs a filesystem device.
    pub const ADD_FS: &str = "vm.add-fs";
    /// `PUT`: removes a device.
    pub const REMOVE_DEVICE: &str = "vm.remove-device";
    /// `PUT`: how the guest's memory is read.
    pub const MEMORY_READ_ADVICE: &str = "vm.memory-read-advice";
}

//! Every request the driver sends, as data: its method, its path and its JSON body. Descriptors
//! a request lends ride beside it ([`super::ApiClient::call`]).

use http::Method;
use serde::Serialize;

use super::model::{
    Action, ActionType, Balloon, BalloonUpdate, BootSource, DirtyBitmap, Drive, DriveUpdate,
    HintingStart, HotplugMemory, HotplugMemoryUpdate, MachineConfig, MemoryLayers,
    MemoryReadAdvice, NetworkInterface, NetworkInterfaceUpdate, Pmem, SnapshotCreate, SnapshotLoad,
    VcpuCgroup, VmRunState, VmState, Vsock, WrittenPages,
};

/// One request of the Firecracker API.
#[derive(Clone, Debug, PartialEq)]
pub enum ApiCall {
    /// `PUT /machine-config`.
    MachineConfig(MachineConfig),
    /// `PUT /vcpu-cgroup`.
    VcpuCgroup(VcpuCgroup),
    /// `PUT /cpu-config` with a CPU template in the helper's format.
    CpuConfig(serde_json::Value),
    /// `PUT /hotplug/memory`.
    HotplugMemory(HotplugMemory),
    /// `PUT /boot-source`.
    BootSource(BootSource),
    /// `PUT /drives/{id}`.
    Drive(Drive),
    /// `PUT /pmem/{id}`.
    Pmem(Pmem),
    /// `PUT /vsock`.
    Vsock(Vsock),
    /// `PUT /network-interfaces/{id}`.
    NetworkInterface(NetworkInterface),
    /// `PUT /balloon`.
    Balloon(Balloon),
    /// `PUT /actions {InstanceStart}`.
    InstanceStart,
    /// `PUT /written-pages`.
    WrittenPages(WrittenPages),
    /// `PUT /memory-layers`.
    MemoryLayers(MemoryLayers),
    /// `PUT /memory-read-advice`.
    MemoryReadAdvice(MemoryReadAdvice),
    /// `PUT /snapshot/load`.
    SnapshotLoad(SnapshotLoad),
    /// `PUT /snapshot/create`.
    SnapshotCreate(SnapshotCreate),
    /// `PATCH /drives/{id}`.
    PatchDrive(DriveUpdate),
    /// `PATCH /network-interfaces/{id}`.
    PatchNetworkInterface(NetworkInterfaceUpdate),
    /// `PATCH /vm`.
    PatchVm(VmRunState),
    /// `PUT /dirty-pages/harvest`.
    DirtyPagesHarvest(DirtyBitmap),
    /// `PUT /dirty-pages/restore`.
    DirtyPagesRestore(DirtyBitmap),
    /// `PATCH /hotplug/memory`.
    PatchHotplugMemory(HotplugMemoryUpdate),
    /// `GET /hotplug/memory`.
    GetHotplugMemory,
    /// `PATCH /balloon`.
    PatchBalloon(BalloonUpdate),
    /// `PATCH /balloon/hinting/start`.
    StartHinting(HintingStart),
    /// `GET /balloon/hinting/status`.
    GetHintingStatus,
    /// `PATCH /balloon/hinting/stop`.
    StopHinting,
    /// `GET /`: the VM's state; the VMM answers it at once.
    GetInstanceInfo,
}

impl ApiCall {
    /// The request's method.
    pub fn method(&self) -> Method {
        match self {
            ApiCall::PatchDrive(_)
            | ApiCall::PatchNetworkInterface(_)
            | ApiCall::PatchVm(_)
            | ApiCall::PatchHotplugMemory(_)
            | ApiCall::PatchBalloon(_)
            | ApiCall::StartHinting(_)
            | ApiCall::StopHinting => Method::PATCH,
            ApiCall::GetHotplugMemory | ApiCall::GetHintingStatus | ApiCall::GetInstanceInfo => {
                Method::GET
            }
            _ => Method::PUT,
        }
    }

    /// The request's path.
    pub fn path(&self) -> String {
        match self {
            ApiCall::MachineConfig(_) => "/machine-config".into(),
            ApiCall::VcpuCgroup(_) => "/vcpu-cgroup".into(),
            ApiCall::CpuConfig(_) => "/cpu-config".into(),
            ApiCall::HotplugMemory(_)
            | ApiCall::PatchHotplugMemory(_)
            | ApiCall::GetHotplugMemory => "/hotplug/memory".into(),
            ApiCall::BootSource(_) => "/boot-source".into(),
            ApiCall::Drive(drive) => format!("/drives/{}", drive.drive_id),
            ApiCall::PatchDrive(update) => format!("/drives/{}", update.drive_id),
            ApiCall::Pmem(pmem) => format!("/pmem/{}", pmem.id),
            ApiCall::Vsock(_) => "/vsock".into(),
            ApiCall::NetworkInterface(nic) => format!("/network-interfaces/{}", nic.iface_id),
            ApiCall::PatchNetworkInterface(update) => {
                format!("/network-interfaces/{}", update.iface_id)
            }
            ApiCall::Balloon(_) | ApiCall::PatchBalloon(_) => "/balloon".into(),
            ApiCall::StartHinting(_) => "/balloon/hinting/start".into(),
            ApiCall::GetHintingStatus => "/balloon/hinting/status".into(),
            ApiCall::StopHinting => "/balloon/hinting/stop".into(),
            ApiCall::InstanceStart => "/actions".into(),
            ApiCall::WrittenPages(_) => "/written-pages".into(),
            ApiCall::MemoryLayers(_) => "/memory-layers".into(),
            ApiCall::MemoryReadAdvice(_) => "/memory-read-advice".into(),
            ApiCall::SnapshotLoad(_) => "/snapshot/load".into(),
            ApiCall::SnapshotCreate(_) => "/snapshot/create".into(),
            ApiCall::PatchVm(_) => "/vm".into(),
            ApiCall::DirtyPagesHarvest(_) => "/dirty-pages/harvest".into(),
            ApiCall::DirtyPagesRestore(_) => "/dirty-pages/restore".into(),
            ApiCall::GetInstanceInfo => "/".into(),
        }
    }

    /// The request's name in errors and logs.
    pub fn name(&self) -> &'static str {
        match self {
            ApiCall::MachineConfig(_) => "PUT /machine-config",
            ApiCall::VcpuCgroup(_) => "PUT /vcpu-cgroup",
            ApiCall::CpuConfig(_) => "PUT /cpu-config",
            ApiCall::HotplugMemory(_) => "PUT /hotplug/memory",
            ApiCall::BootSource(_) => "PUT /boot-source",
            ApiCall::Drive(_) => "PUT /drives",
            ApiCall::Pmem(_) => "PUT /pmem",
            ApiCall::Vsock(_) => "PUT /vsock",
            ApiCall::NetworkInterface(_) => "PUT /network-interfaces",
            ApiCall::Balloon(_) => "PUT /balloon",
            ApiCall::InstanceStart => "PUT /actions InstanceStart",
            ApiCall::WrittenPages(_) => "PUT /written-pages",
            ApiCall::MemoryLayers(_) => "PUT /memory-layers",
            ApiCall::MemoryReadAdvice(_) => "PUT /memory-read-advice",
            ApiCall::SnapshotLoad(_) => "PUT /snapshot/load",
            ApiCall::SnapshotCreate(_) => "PUT /snapshot/create",
            ApiCall::PatchDrive(_) => "PATCH /drives",
            ApiCall::PatchNetworkInterface(_) => "PATCH /network-interfaces",
            ApiCall::PatchVm(VmRunState::Paused) => "PATCH /vm Paused",
            ApiCall::PatchVm(VmRunState::Resumed) => "PATCH /vm Resumed",
            ApiCall::DirtyPagesHarvest(_) => "PUT /dirty-pages/harvest",
            ApiCall::DirtyPagesRestore(_) => "PUT /dirty-pages/restore",
            ApiCall::PatchHotplugMemory(_) => "PATCH /hotplug/memory",
            ApiCall::GetHotplugMemory => "GET /hotplug/memory",
            ApiCall::PatchBalloon(_) => "PATCH /balloon",
            ApiCall::StartHinting(_) => "PATCH /balloon/hinting/start",
            ApiCall::GetHintingStatus => "GET /balloon/hinting/status",
            ApiCall::StopHinting => "PATCH /balloon/hinting/stop",
            ApiCall::GetInstanceInfo => "GET /",
        }
    }

    /// The request's JSON body; none for a `GET` and for a stop of a hinting run.
    pub fn body(&self) -> Result<Option<Vec<u8>>, serde_json::Error> {
        fn json<T: Serialize>(value: &T) -> Result<Option<Vec<u8>>, serde_json::Error> {
            serde_json::to_vec(value).map(Some)
        }
        match self {
            ApiCall::MachineConfig(body) => json(body),
            ApiCall::VcpuCgroup(body) => json(body),
            ApiCall::CpuConfig(body) => json(body),
            ApiCall::HotplugMemory(body) => json(body),
            ApiCall::BootSource(body) => json(body),
            ApiCall::Drive(body) => json(body),
            ApiCall::Pmem(body) => json(body),
            ApiCall::Vsock(body) => json(body),
            ApiCall::NetworkInterface(body) => json(body),
            ApiCall::Balloon(body) => json(body),
            ApiCall::InstanceStart => json(&Action {
                action_type: ActionType::InstanceStart,
            }),
            ApiCall::WrittenPages(body) => json(body),
            ApiCall::MemoryLayers(body) => json(body),
            ApiCall::MemoryReadAdvice(body) => json(body),
            ApiCall::SnapshotLoad(body) => json(body),
            ApiCall::SnapshotCreate(body) => json(body),
            ApiCall::PatchDrive(body) => json(body),
            ApiCall::PatchNetworkInterface(body) => json(body),
            ApiCall::PatchVm(state) => json(&VmState { state: *state }),
            ApiCall::DirtyPagesHarvest(body) | ApiCall::DirtyPagesRestore(body) => json(body),
            ApiCall::PatchHotplugMemory(body) => json(body),
            ApiCall::PatchBalloon(body) => json(body),
            ApiCall::StartHinting(body) => json(body),
            ApiCall::GetHotplugMemory
            | ApiCall::GetHintingStatus
            | ApiCall::StopHinting
            | ApiCall::GetInstanceInfo => Ok(None),
        }
    }
}

#[cfg(test)]
#[path = "call.test.rs"]
mod tests;

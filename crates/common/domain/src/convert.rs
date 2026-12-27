//! Conversions between the generated models of the public API and the validated types: from a
//! model each conversion checks every bound; to a model it cannot fail.

use agentrun_api::models;
use agentrun_network_policy::EgressMode;
use snafu::ResultExt;

use crate::class::{FlowLimits, SandboxClass, SandboxLimits, TokenRate};
use crate::error::{DomainError, EncodeSnafu, Result};
use crate::mount::{GuestPath, MountAccess, MountSlot, MountSlots, ProviderName, SlotName, Volume};
use crate::network::GuestNetworkShape;
use crate::shape::{BootShape, MemResize, MemResizeMode, Size, VcpusResize};
use crate::template::TemplatePin;
use crate::warm::{StartDigest, WarmScope};

impl From<models::SandboxMountAccess> for MountAccess {
    fn from(access: models::SandboxMountAccess) -> Self {
        match access {
            models::SandboxMountAccess::ReadOnly => MountAccess::ReadOnly,
            models::SandboxMountAccess::Exclusive => MountAccess::Exclusive,
            models::SandboxMountAccess::SharedWrite => MountAccess::SharedWrite,
        }
    }
}

impl From<MountAccess> for models::SandboxMountAccess {
    fn from(access: MountAccess) -> Self {
        match access {
            MountAccess::ReadOnly => models::SandboxMountAccess::ReadOnly,
            MountAccess::Exclusive => models::SandboxMountAccess::Exclusive,
            MountAccess::SharedWrite => models::SandboxMountAccess::SharedWrite,
        }
    }
}

impl TryFrom<&models::TemplateMountSlot> for MountSlot {
    type Error = DomainError;

    fn try_from(slot: &models::TemplateMountSlot) -> Result<Self> {
        Ok(MountSlot::new(
            SlotName::parse(&slot.name)?,
            ProviderName::parse(&slot.provider)?,
            slot.access.into(),
            slot.guest_path
                .as_deref()
                .map(GuestPath::parse)
                .transpose()?,
            slot.volume.as_deref().map(Volume::parse).transpose()?,
            slot.required.unwrap_or(true),
        ))
    }
}

impl From<&MountSlot> for models::TemplateMountSlot {
    fn from(slot: &MountSlot) -> Self {
        models::TemplateMountSlot {
            name: slot.name().to_string(),
            guest_path: slot.guest_path().map(ToString::to_string),
            provider: slot.provider().to_string(),
            volume: slot.volume().map(ToString::to_string),
            access: slot.access().into(),
            required: Some(slot.required()),
        }
    }
}

impl TryFrom<&[models::TemplateMountSlot]> for MountSlots {
    type Error = DomainError;

    fn try_from(slots: &[models::TemplateMountSlot]) -> Result<Self> {
        MountSlots::new(
            slots
                .iter()
                .map(MountSlot::try_from)
                .collect::<Result<Vec<_>>>()?,
        )
    }
}

impl From<&MountSlots> for Vec<models::TemplateMountSlot> {
    fn from(slots: &MountSlots) -> Self {
        slots.as_slice().iter().map(Into::into).collect()
    }
}

impl From<models::MemResizeMode> for MemResizeMode {
    fn from(mode: models::MemResizeMode) -> Self {
        match mode {
            models::MemResizeMode::Grow => MemResizeMode::Grow,
            models::MemResizeMode::GrowAndShrink => MemResizeMode::GrowAndShrink,
        }
    }
}

impl From<MemResizeMode> for models::MemResizeMode {
    fn from(mode: MemResizeMode) -> Self {
        match mode {
            MemResizeMode::Grow => models::MemResizeMode::Grow,
            MemResizeMode::GrowAndShrink => models::MemResizeMode::GrowAndShrink,
        }
    }
}

impl TryFrom<&models::MemResize> for MemResize {
    type Error = DomainError;

    fn try_from(resize: &models::MemResize) -> Result<Self> {
        MemResize::new(resize.mode.into(), resize.max_mib)
    }
}

impl From<MemResize> for models::MemResize {
    fn from(resize: MemResize) -> Self {
        models::MemResize {
            mode: resize.mode().into(),
            max_mib: resize.max_mib(),
        }
    }
}

impl TryFrom<&models::VcpusResize> for VcpusResize {
    type Error = DomainError;

    fn try_from(resize: &models::VcpusResize) -> Result<Self> {
        VcpusResize::new(resize.max_vcpus)
    }
}

impl From<VcpusResize> for models::VcpusResize {
    fn from(resize: VcpusResize) -> Self {
        models::VcpusResize {
            max_vcpus: resize.max_vcpus(),
        }
    }
}

impl BootShape {
    /// The shape a boot source asks for, with `default` filling the vCPUs or the memory it does
    /// not name.
    pub fn of_boot_source(source: &models::BootSource, default: Size) -> Result<Self> {
        let size = Size::new(
            source.vcpus.unwrap_or(default.vcpus()),
            source.mem_mib.unwrap_or(default.mem_mib()),
        )?;
        BootShape::at_create(
            size,
            source
                .vcpus_resize
                .as_ref()
                .map(VcpusResize::try_from)
                .transpose()?,
            source
                .mem_resize
                .as_ref()
                .map(MemResize::try_from)
                .transpose()?,
        )
    }
}

impl TryFrom<&models::BootSource> for TemplatePin {
    type Error = DomainError;

    fn try_from(source: &models::BootSource) -> Result<Self> {
        TemplatePin::parse(&source.template)
    }
}

impl From<models::SandboxClass> for SandboxClass {
    fn from(class: models::SandboxClass) -> Self {
        match class {
            models::SandboxClass::LatencySensitive => SandboxClass::LatencySensitive,
            models::SandboxClass::BestEffort => SandboxClass::BestEffort,
        }
    }
}

impl From<SandboxClass> for models::SandboxClass {
    fn from(class: SandboxClass) -> Self {
        match class {
            SandboxClass::LatencySensitive => models::SandboxClass::LatencySensitive,
            SandboxClass::BestEffort => models::SandboxClass::BestEffort,
        }
    }
}

impl TryFrom<&models::TokenRate> for TokenRate {
    type Error = DomainError;

    fn try_from(rate: &models::TokenRate) -> Result<Self> {
        TokenRate::new(rate.bytes_per_sec, rate.operations_per_sec, rate.burst_secs)
    }
}

impl From<TokenRate> for models::TokenRate {
    fn from(rate: TokenRate) -> Self {
        models::TokenRate {
            bytes_per_sec: rate.bytes_per_sec(),
            operations_per_sec: rate.operations_per_sec(),
            burst_secs: rate.burst_secs(),
        }
    }
}

impl TryFrom<&models::SandboxLimits> for SandboxLimits {
    type Error = DomainError;

    fn try_from(limits: &models::SandboxLimits) -> Result<Self> {
        let rates = SandboxLimits::new(
            limits.disk.as_ref().map(TokenRate::try_from).transpose()?,
            limits
                .egress
                .as_ref()
                .map(TokenRate::try_from)
                .transpose()?,
        );
        let flows = limits.flows.as_ref().map(FlowLimits::try_from);
        Ok(rates.with_flows(flows.transpose()?))
    }
}

impl From<SandboxLimits> for models::SandboxLimits {
    fn from(limits: SandboxLimits) -> Self {
        models::SandboxLimits {
            disk: limits.disk().map(Into::into),
            egress: limits.egress().map(Into::into),
            flows: limits.flows().map(|flows| models::FlowLimits {
                new_per_sec: flows.new_per_sec(),
                open: flows.open(),
            }),
        }
    }
}

impl TryFrom<&models::FlowLimits> for FlowLimits {
    type Error = DomainError;

    fn try_from(flows: &models::FlowLimits) -> Result<Self> {
        FlowLimits::new(flows.new_per_sec, flows.open)
    }
}

fn egress_mode(mode: models::EgressMode) -> EgressMode {
    match mode {
        models::EgressMode::Native => EgressMode::Native,
    }
}

impl TryFrom<&models::NetworkInput> for GuestNetworkShape {
    type Error = DomainError;

    fn try_from(network: &models::NetworkInput) -> Result<Self> {
        GuestNetworkShape::new(
            egress_mode(network.egress_mode),
            network.adapter_profile_version,
        )
    }
}

impl WarmScope {
    /// The scope of stock of a profile that names `network`, as [`WarmScope::of_network`] over
    /// the network input's JSON.
    pub fn of_network_input(
        limits: &SandboxLimits,
        network: &models::NetworkInput,
    ) -> Result<Self> {
        let network = serde_json::to_value(network).context(EncodeSnafu {
            what: "network input",
        })?;
        WarmScope::of_network(limits, &network)
    }
}

impl StartDigest {
    /// The digest of a template version's start, as [`StartDigest::of_start`] over its JSON.
    pub fn of_template_start(start: &models::TemplateStart) -> Result<Self> {
        let start = serde_json::to_value(start).context(EncodeSnafu { what: "start" })?;
        StartDigest::of_start(&start)
    }
}

#[cfg(test)]
#[path = "convert.test.rs"]
mod tests;

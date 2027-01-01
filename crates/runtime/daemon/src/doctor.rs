//! `agentrund --doctor`: the host as a start of this node judges it, with the same probes and the
//! same proofs, one line per feature.
//!
//! A feature that no start asks for (one of a device the node does not serve, one decided only
//! once the driver is composed) is looked at and refuses nothing. One whose proof did not run is
//! told as unproven and refuses nothing either.

use std::path::{Path, PathBuf};

use agentrun_capability::{DoctorReport, HostCapability, HostProber, Prober, Process, Setting};
use agentrun_node_config::{Backend as Configured, NodeConfiguration};

use crate::backend::{
    BackendKind, belongs_to, choose, decided_capabilities, probe_context, prove_at_start,
};

/// What the doctor judges where it is named no node file: what every node needs of its host,
/// whatever its file says.
const OF_EVERY_NODE: [HostCapability; 4] = [
    HostCapability::Kvm,
    HostCapability::Landlock,
    HostCapability::CgroupV2,
    HostCapability::CloneIntoCgroup,
];

/// Every probe run once, and with `proofs` every proof a start runs, one line per feature (or
/// JSON); answers the report's text and whether nothing refuses the host.
pub fn doctor(
    configuration: Option<&NodeConfiguration>,
    json: bool,
    proofs: bool,
) -> (String, bool) {
    let report = examine(configuration, proofs);
    let text = if json {
        report
            .to_json()
            .unwrap_or_else(|error| format!("{{\"error\":\"{error}\"}}"))
    } else {
        report.lines().join("\n")
    };
    (text, report.passed())
}

/// The backend a start of `configuration` runs; what refuses the choice.
fn backend(
    configuration: &NodeConfiguration,
    prober: &HostProber,
) -> crate::error::Result<BackendKind> {
    let development = configuration.vmm.backend == Some(Configured::Simulated);
    choose(configuration, development, |kind| {
        let capability = kind.capability();
        capability.is_some_and(|capability| prober.probe(capability).present)
    })
}

/// What the processes of a node decide of its host at their starts, each capability once.
fn decided(
    kind: BackendKind,
    configuration: &NodeConfiguration,
) -> Vec<(HostCapability, Option<Setting>)> {
    let mut decided = match kind {
        // The development profile asks nothing of its host.
        BackendKind::Simulated => return Vec::new(),
        real => decided_capabilities(Process::Control, Some(real), configuration),
    };
    for process in [Process::Network, Process::Remote] {
        for (capability, setting) in decided_capabilities(process, None, configuration) {
            if !decided.iter().any(|(known, _)| *known == capability) {
                decided.push((capability, setting));
            }
        }
    }
    decided
}

fn examine(configuration: Option<&NodeConfiguration>, proofs: bool) -> DoctorReport {
    let mut prober = HostProber::new(probe_context(configuration));
    let pvm = crate::guest_kernel::is_pvm_host();
    let chosen =
        configuration.map(|configuration| (configuration, backend(configuration, &prober)));
    let (kind, wanted, refusal) = match &chosen {
        Some((configuration, Ok(kind))) => (
            Some(*kind),
            decided(*kind, configuration),
            crate::guest_kernel::refusal(*kind, configuration, pvm),
        ),
        Some((_, Err(error))) => (None, Vec::new(), Some(error.to_string())),
        None => (None, OF_EVERY_NODE.map(|of| (of, None)).to_vec(), None),
    };
    let mut warnings = Vec::new();
    if proofs && cfg!(target_os = "linux") {
        if !rustix::process::geteuid().is_root() {
            warnings.push(
                "not root: no proof ran, and what a proof decides is told as unproven".to_owned(),
            );
        } else if refusal.is_none() {
            // The proofs of a backend boot the node's guest kernel: a refused one boots none.
            let nothing = NodeConfiguration::default();
            let configuration = configuration.unwrap_or(&nothing);
            prove(kind, &mut prober, &wanted, configuration);
        }
    }
    let beside: Vec<HostCapability> = HostCapability::ALL
        .iter()
        .copied()
        .filter(|capability| {
            kind.is_none_or(|kind| kind == BackendKind::Simulated || belongs_to(*capability, kind))
                && !wanted.iter().any(|(decided, _)| decided == capability)
        })
        .collect();
    let mut report = DoctorReport::run(&prober, &wanted, &beside);
    report.warnings.extend(warnings);
    let kvm = report
        .row(HostCapability::Kvm)
        .is_some_and(|row| row.present);
    if let Some(release) = report.host.kernel.as_deref().filter(|_| kvm) {
        report.host.kvm_abi = crate::backend::kvm_abi(release, pvm)
            .ok()
            .map(|class| class.to_string());
    }
    report.refuse(refusal);
    if let Some(configuration) = configuration.filter(|_| cfg!(target_os = "linux")) {
        let host = crate::setup::HostState::of_this_host();
        report
            .warnings
            .extend(crate::setup::unmet(configuration, &host));
        let named = agentrun_identity::NodeId::parse(&configuration.node.node_id);
        if let Ok(node) = named
            && configuration.network.native.enabled
            && rustix::process::geteuid().is_root()
        {
            let names = agentrun_net::HostNames::new(node);
            let direct = configuration.network.native.direct_selectors();
            let blocked = crate::native::blocked_direct(&names, &direct.unwrap_or_default());
            let warned = blocked
                .iter()
                .map(|line| format!("network.native.trusted_direct serves nothing: {line}"));
            report.warnings.extend(warned);
        }
        report.add_guests(crate::guest_firmware::lines(configuration, &prober));
    }
    report
}

/// Runs the proofs a start of this node runs. An answer the node keeps already is taken, and a
/// new one is kept beside it; where the node keeps none yet, this one leaves nothing in its
/// directory, which its first start makes as it needs it.
fn prove(
    kind: Option<BackendKind>,
    prober: &mut HostProber,
    wanted: &[(HostCapability, Option<Setting>)],
    configuration: &NodeConfiguration,
) {
    let kind = kind.unwrap_or(BackendKind::Simulated);
    let kept = configuration.node.system_dir.join("proofs").is_dir();
    if kept || kind == BackendKind::Simulated {
        return prove_at_start(kind, prober, wanted, configuration);
    }
    let own = Scratch(PathBuf::from(format!(
        "/run/agentrund-doctor-{}",
        std::process::id()
    )));
    let mut elsewhere = configuration.clone();
    elsewhere.node.system_dir.clone_from(&own.0);
    prove_at_start(kind, prober, wanted, &elsewhere);
}

/// A directory of the doctor's, removed with it.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let at: &Path = &self.0;
        if let Err(error) = std::fs::remove_dir_all(at)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(directory = %at.display(), %error, "the doctor's directory stays");
        }
    }
}

#[cfg(test)]
#[path = "doctor.test.rs"]
mod tests;

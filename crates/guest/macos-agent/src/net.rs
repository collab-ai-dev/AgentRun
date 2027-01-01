//! The guest network: the one Ethernet service set manual with `networksetup`, with permanent
//! neighbours for the gateways, and the agent's own configd service where the IPv4 address is
//! link-local (configd publishes no state for a manual service with such an address, so it would
//! never be primary, get no default route, and on a node without IPv6 leave the guest with no
//! resolver).
//!
//! 1. Find the service: exactly one `(<n>) <name>` or `(*) <name>` line followed by a hardware
//!    port line on an `en*` device. None yet is retryable "not yet"; more than one is invalid.
//! 2. Validate: MTU 1,280 to 65,535, a family at least, the gateway MAC as six two-hex-digit
//!    octets (lowercased), prefixes 1 to 32 and 1 to 128, addresses that parse.
//! 3. Commands, in order; a command fails on a non-zero status or `** Error` in its output, and
//!    `scutil` on any output at all. Every failure is retryable "not yet". Early in a boot the MTU
//!    is refused until configd has named the interface, and `arp -S` until the link's route is there:
//!    those two are tried again here, for [`SETTLE`] in all, so that the node need not send the
//!    network once more and have all of it set from the start.
//! 4. On a resume onto another network, first forget the old neighbours and the agent's own
//!    service (those failures are logged and ignored), and after the commands flush the
//!    resolver's caches.

use std::fmt::Write as _;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::{Duration, Instant};

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{GuestAddress, GuestNativeNetwork};

/// `networksetup`.
pub const NETWORKSETUP: &str = "/usr/sbin/networksetup";
/// `arp`.
pub const ARP: &str = "/usr/sbin/arp";
/// `ndp`.
pub const NDP: &str = "/usr/sbin/ndp";
/// `scutil`.
pub const SCUTIL: &str = "/usr/sbin/scutil";
/// `dscacheutil`.
pub const DSCACHEUTIL: &str = "/usr/bin/dscacheutil";
/// `killall`.
pub const KILLALL: &str = "/usr/bin/killall";

/// The agent's own configd service.
pub const OWN_SERVICE: &str = "State:/Network/Service/agentrun-native";

/// How long one application waits, in all, for what its commands are refused for early in a boot.
/// With the commands themselves it stays below what the node gives one exchange.
pub const SETTLE: Duration = Duration::from_secs(2);
/// The time from such a refusal to the next try.
const SETTLE_PACE: Duration = Duration::from_millis(20);

/// A network service and its device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkService {
    pub name: String,
    pub device: String,
}

/// The retryable "not yet": the node retries on the same connection within the boot deadline.
pub fn not_yet(message: impl Into<String>) -> AgentError {
    AgentError {
        code: agentrun_guest_wire::AgentErrorCode::Internal,
        message: message.into(),
        retryable: true,
    }
}

/// The services of `networksetup -listnetworkserviceorder`, each with its device.
pub fn parse_service_order(text: &str) -> Vec<NetworkService> {
    let mut services = Vec::new();
    let mut pending: Option<String> = None;
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("(Hardware Port:") {
            if let Some(name) = pending.take()
                && let Some((_, device)) = rest.rsplit_once("Device:")
            {
                let device = device.trim().trim_end_matches(')').trim();
                services.push(NetworkService {
                    name,
                    device: device.to_string(),
                });
            }
            continue;
        }
        pending = service_name(line);
    }
    services
}

/// The name of a `(<n>) <name>` or `(*) <name>` line.
fn service_name(line: &str) -> Option<String> {
    let rest = line.strip_prefix('(')?;
    let (mark, name) = rest.split_once(')')?;
    let numbered = !mark.is_empty() && mark.bytes().all(|b| b.is_ascii_digit());
    (numbered || mark == "*")
        .then(|| name.trim().to_string())
        .filter(|name| !name.is_empty())
}

/// The one service on an `en*` device.
pub fn select_service(services: Vec<NetworkService>) -> Result<NetworkService, AgentError> {
    let mut ethernet: Vec<NetworkService> = services
        .into_iter()
        .filter(|service| {
            service
                .device
                .strip_prefix("en")
                .is_some_and(|unit| !unit.is_empty() && unit.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect();
    match ethernet.len() {
        0 => Err(not_yet("no network service is on an Ethernet device yet")),
        1 => Ok(ethernet.remove(0)),
        count => Err(agentrun_agent_core::invalid(format!(
            "{count} network services are on Ethernet devices; the guest takes one"
        ))),
    }
}

/// An IPv4 address as the commands take it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ipv4Plan {
    pub address: Ipv4Addr,
    pub mask: Ipv4Addr,
    pub gateway: Ipv4Addr,
}

/// An IPv6 address as the commands take it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ipv6Plan {
    pub address: Ipv6Addr,
    pub prefix: u32,
    pub gateway: Ipv6Addr,
}

/// A validated network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkPlan {
    pub mtu: u32,
    pub gateway_mac: String,
    pub ipv4: Option<Ipv4Plan>,
    pub ipv6: Option<Ipv6Plan>,
    pub dns: Option<IpAddr>,
}

impl NetworkPlan {
    /// Whether the IPv4 address is link-local, so the agent's own service carries it.
    pub fn link_local(&self) -> bool {
        self.ipv4.is_some_and(|ipv4| ipv4.address.is_link_local())
    }
}

/// The dotted mask of an IPv4 prefix of 1 to 32.
pub fn dotted_mask(prefix: u32) -> Ipv4Addr {
    Ipv4Addr::from(u32::MAX << (32 - prefix.clamp(1, 32)))
}

fn mac(text: &str) -> Option<String> {
    let octets: Vec<&str> = text.split(':').collect();
    (octets.len() == 6
        && octets
            .iter()
            .all(|octet| octet.len() == 2 && octet.bytes().all(|b| b.is_ascii_hexdigit())))
    .then(|| text.to_ascii_lowercase())
}

fn address<T: std::str::FromStr>(text: &str, what: &str) -> Result<T, AgentError> {
    text.parse()
        .map_err(|_| agentrun_agent_core::invalid(format!("the {what} `{text}` is no address")))
}

fn ipv4(given: &GuestAddress) -> Result<Ipv4Plan, AgentError> {
    if !(1..=32).contains(&given.prefix_len) {
        return Err(agentrun_agent_core::invalid(
            "an IPv4 prefix is 1 to 32 bits",
        ));
    }
    Ok(Ipv4Plan {
        address: address(&given.address, "IPv4 address")?,
        mask: dotted_mask(given.prefix_len),
        gateway: address(&given.gateway, "IPv4 gateway")?,
    })
}

fn ipv6(given: &GuestAddress) -> Result<Ipv6Plan, AgentError> {
    if !(1..=128).contains(&given.prefix_len) {
        return Err(agentrun_agent_core::invalid(
            "an IPv6 prefix is 1 to 128 bits",
        ));
    }
    Ok(Ipv6Plan {
        address: address(&given.address, "IPv6 address")?,
        prefix: given.prefix_len,
        gateway: address(&given.gateway, "IPv6 gateway")?,
    })
}

/// Validates a network.
pub fn validate(network: &GuestNativeNetwork) -> Result<NetworkPlan, AgentError> {
    if !(1_280..=65_535).contains(&network.mtu) {
        return Err(agentrun_agent_core::invalid(
            "a macOS guest's MTU is 1,280 to 65,535",
        ));
    }
    if network.ipv4.is_none() && network.ipv6.is_none() {
        return Err(agentrun_agent_core::invalid(
            "a network carries a family at least",
        ));
    }
    let gateway_mac = mac(&network.gateway_mac).ok_or_else(|| {
        agentrun_agent_core::invalid("the gateway MAC is six two-hex-digit octets")
    })?;
    Ok(NetworkPlan {
        mtu: network.mtu,
        gateway_mac,
        ipv4: network.ipv4.as_ref().map(ipv4).transpose()?,
        ipv6: network.ipv6.as_ref().map(ipv6).transpose()?,
        dns: network
            .dns
            .as_deref()
            .map(|dns| address(dns, "resolver"))
            .transpose()?,
    })
}

/// How a command's outcome is judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Judge {
    /// Fails on a non-zero status or `** Error` in its output.
    Status,
    /// As [`Judge::Status`], and early in a boot a refusal passes soon.
    Settles,
    /// `scutil`: fails on a non-zero status or any output at all.
    Silent,
    /// Failures are logged and ignored.
    Ignored,
}

/// One command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub program: &'static str,
    pub args: Vec<String>,
    pub stdin: Option<String>,
    pub judge: Judge,
}

impl Step {
    fn new(program: &'static str, args: &[&str], judge: Judge) -> Step {
        Step {
            program,
            args: args.iter().map(|arg| (*arg).to_string()).collect(),
            stdin: None,
            judge,
        }
    }

    /// The command as a log line names it.
    pub fn describe(&self) -> String {
        let program = self.program.rsplit('/').next().unwrap_or(self.program);
        format!("{program} {}", self.args.join(" "))
    }
}

/// What a command did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}

/// Whether `outcome` is a failure by `judge`.
pub fn failed(judge: Judge, outcome: &Outcome) -> bool {
    match judge {
        Judge::Status | Judge::Settles | Judge::Ignored => {
            !outcome.success || outcome.stdout.contains("** Error")
        }
        Judge::Silent => !outcome.success || !outcome.stdout.trim().is_empty(),
    }
}

/// The commands that apply `plan` to `service`.
pub fn apply_steps(plan: &NetworkPlan, service: &NetworkService) -> Vec<Step> {
    let svc = service.name.as_str();
    let dev = service.device.as_str();
    let mac = plan.gateway_mac.as_str();
    let mut steps = vec![
        Step::new(
            NETWORKSETUP,
            &["-setnetworkserviceenabled", svc, "on"],
            Judge::Status,
        ),
        Step::new(
            NETWORKSETUP,
            &["-setMTU", dev, &plan.mtu.to_string()],
            Judge::Settles,
        ),
    ];
    match plan.ipv4 {
        Some(ipv4) => {
            let gateway = ipv4.gateway.to_string();
            steps.push(Step::new(
                NETWORKSETUP,
                &[
                    "-setmanual",
                    svc,
                    &ipv4.address.to_string(),
                    &ipv4.mask.to_string(),
                    &gateway,
                ],
                Judge::Status,
            ));
            steps.push(Step::new(ARP, &["-S", &gateway, mac], Judge::Settles));
        }
        None => steps.push(Step::new(NETWORKSETUP, &["-setv4off", svc], Judge::Status)),
    }
    match plan.ipv6 {
        Some(ipv6) => {
            let gateway = ipv6.gateway.to_string();
            steps.push(Step::new(
                NETWORKSETUP,
                &[
                    "-setv6manual",
                    svc,
                    &ipv6.address.to_string(),
                    &ipv6.prefix.to_string(),
                    &gateway,
                ],
                Judge::Status,
            ));
            steps.push(Step::new(
                NDP,
                &["-s", &format!("{gateway}%{dev}"), mac],
                Judge::Status,
            ));
        }
        None => steps.push(Step::new(NETWORKSETUP, &["-setv6off", svc], Judge::Status)),
    }
    let dns = match plan.dns {
        Some(dns) if !plan.link_local() => dns.to_string(),
        _ => "Empty".to_string(),
    };
    steps.push(Step::new(
        NETWORKSETUP,
        &["-setdnsservers", svc, &dns],
        Judge::Status,
    ));
    if let Some(ipv4) = plan.ipv4.filter(|_| plan.link_local()) {
        let mut script = String::new();
        let _ = write!(
            script,
            "d.init\nd.add Addresses * {}\nd.add SubnetMasks * {}\nd.add Router {}\n\
             d.add InterfaceName {dev}\nd.add OverridePrimary # 1\nset {OWN_SERVICE}/IPv4\n",
            ipv4.address, ipv4.mask, ipv4.gateway
        );
        if let Some(dns) = plan.dns {
            let _ = write!(
                script,
                "d.init\nd.add ServerAddresses * {dns}\nset {OWN_SERVICE}/DNS\n"
            );
        }
        steps.push(Step {
            program: SCUTIL,
            args: Vec::new(),
            stdin: Some(script),
            judge: Judge::Silent,
        });
    }
    steps
}

/// The commands that forget what `old` left before a resume applies `new`.
pub fn cleanup_steps(old: &NetworkPlan, new: &NetworkPlan, device: &str) -> Vec<Step> {
    let mut steps = Vec::new();
    if let Some(old4) = old.ipv4
        && new.ipv4.map(|new4| new4.gateway) != Some(old4.gateway)
    {
        steps.push(Step::new(
            ARP,
            &["-d", &old4.gateway.to_string()],
            Judge::Ignored,
        ));
    }
    if old.link_local() {
        steps.push(Step {
            program: SCUTIL,
            args: Vec::new(),
            stdin: Some(format!(
                "remove {OWN_SERVICE}/IPv4\nremove {OWN_SERVICE}/DNS\n"
            )),
            judge: Judge::Ignored,
        });
    }
    if let Some(old6) = old.ipv6 {
        steps.push(Step::new(
            NDP,
            &["-d", &format!("{}%{device}", old6.gateway)],
            Judge::Ignored,
        ));
    }
    steps
}

/// The commands that flush the resolver's caches after a resume moved the network.
pub fn flush_steps() -> Vec<Step> {
    vec![
        Step::new(DSCACHEUTIL, &["-flushcache"], Judge::Ignored),
        Step::new(KILLALL, &["-HUP", "mDNSResponder"], Judge::Ignored),
    ]
}

/// Runs commands.
pub trait CommandRunner: Send + Sync {
    /// Runs one command to its end.
    fn run(&self, step: &Step) -> std::io::Result<Outcome>;
}

/// Runs the system's commands.
#[derive(Clone, Debug, Default)]
pub struct SystemRunner {
    spawns: crate::spawn::SpawnGate,
}

impl SystemRunner {
    /// A runner whose children start under the agent's spawn gate.
    pub fn new(spawns: crate::spawn::SpawnGate) -> SystemRunner {
        SystemRunner { spawns }
    }
}

impl CommandRunner for SystemRunner {
    fn run(&self, step: &Step) -> std::io::Result<Outcome> {
        use std::io::Write;
        use std::process::{Command, Stdio};

        let mut command = Command::new(step.program);
        command
            .args(&step.args)
            .env_clear()
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .stdin(if step.stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = self.spawns.spawn(&mut command)?;
        if let (Some(text), Some(mut stdin)) = (&step.stdin, child.stdin.take()) {
            stdin.write_all(text.as_bytes())?;
        }
        let output = child.wait_with_output()?;
        Ok(Outcome {
            success: output.status.success(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

/// Runs `step`; a failure of a judged step is "not yet", one of an ignored step is noted.
fn run_step(
    runner: &dyn CommandRunner,
    step: &Step,
    note: &dyn Fn(&str),
) -> Result<(), AgentError> {
    let outcome = runner
        .run(step)
        .map_err(|error| not_yet(format!("`{}` did not run: {error}", step.describe())));
    let failure = match outcome {
        Ok(outcome) if !failed(step.judge, &outcome) => return Ok(()),
        Ok(outcome) => format!(
            "`{}` failed: {}{}",
            step.describe(),
            outcome.stdout.trim(),
            outcome.stderr.trim()
        ),
        Err(error) => error.message,
    };
    if step.judge == Judge::Ignored {
        note(&format!("ignored: {failure}"));
        return Ok(());
    }
    Err(not_yet(failure))
}

/// Applies `network` to the guest's one Ethernet service; on a resume, moves off `previous`
/// first and flushes the resolver's caches after.
pub fn apply(
    runner: &dyn CommandRunner,
    network: &GuestNativeNetwork,
    previous: Option<&GuestNativeNetwork>,
    resume: bool,
    note: &dyn Fn(&str),
) -> Result<NetworkService, AgentError> {
    apply_within(runner, network, previous, resume, SETTLE, note)
}

/// [`apply`], waiting for `settle` in all.
fn apply_within(
    runner: &dyn CommandRunner,
    network: &GuestNativeNetwork,
    previous: Option<&GuestNativeNetwork>,
    resume: bool,
    settle: Duration,
    note: &dyn Fn(&str),
) -> Result<NetworkService, AgentError> {
    let plan = validate(network)?;
    let order = runner
        .run(&Step::new(
            NETWORKSETUP,
            &["-listnetworkserviceorder"],
            Judge::Status,
        ))
        .map_err(|error| not_yet(format!("cannot list the network services: {error}")))?;
    if !order.success {
        return Err(not_yet("cannot list the network services"));
    }
    let service = select_service(parse_service_order(&order.stdout))?;
    let mut steps = Vec::new();
    if resume && let Some(old) = previous.and_then(|old| validate(old).ok()) {
        steps.extend(cleanup_steps(&old, &plan, &service.device));
    }
    steps.extend(apply_steps(&plan, &service));
    if resume {
        steps.extend(flush_steps());
    }
    let mut left = settle;
    for step in &steps {
        let began = Instant::now();
        let mut outcome = run_step(runner, step, note);
        if step.judge == Judge::Settles && outcome.is_err() {
            while outcome.is_err() && began.elapsed() < left {
                std::thread::sleep(SETTLE_PACE);
                outcome = run_step(runner, step, note);
            }
            left = left.saturating_sub(began.elapsed());
        }
        outcome?;
    }
    Ok(service)
}

#[cfg(test)]
#[path = "net.test.rs"]
mod tests;

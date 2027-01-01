//! The handshake and keepalive.
//!
//! The host sends `Hello` with the wire it speaks and, on a restore, the restore seed. The agent
//! answers `HelloAck` (its wire and build) and `Ready`; an agent answers a host of another major
//! with `HelloAck` and an `unsupported` error, takes nothing the hello carries, and closes. A
//! request before `Hello` answers `conflict`. After the handshake both ends send `Keepalive`
//! after 15 s of silence, so a peer is judged by silence and never a quiet command.
//!
//! An agent that is a service of its own system is bound on the management port before it takes
//! a hello, and its hello carries no seed: until then it answers an error marked retryable.
//!
//! On a restore the agent takes the seed before it answers: it releases a reclaim the capture
//! stopped, thaws what the capture froze, sets the realtime clock unless a hello of the same
//! restore set a later one, writes the machine ID once for each seed, and writes the reclaim age.
//! `Ready` must name the seed's machine ID; a hello retried on a fresh connection carries the
//! same seed.
//!
//! A start's hello also says what the guest gives back while it rests: how often it empties its
//! CPUs' free lists, and when it drops its kernel's caches. The agent takes each one that is
//! there, with a seed or without, and keeps what it was told where one is absent: every later
//! connection says a hello with neither. A guest that keeps no such lists starts as well; one
//! that cannot drop its caches when it is asked to refuses the hello.
//!
//! `Ready` also shows the guest's root and whether its kernel bound a VM generation device; the
//! host holds them to what the guest's specification lays out ([`ReadyExpectation`]) and refuses
//! a guest that differs.

use std::time::Duration;

use crate::operations::{
    Hello, IdleReclaim, Ready, RestoreSeed, RootfsLowerState, RootfsState, RootfsTransport,
};
use crate::version::GuestWireVersion;

/// Both ends send `Keepalive` after this much silence.
pub const KEEPALIVE_AFTER: Duration = Duration::from_secs(15);

/// The node's bound on one connect and exchange.
pub const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(5);

/// The longest one check of an application's readiness takes, asked by the node at a boot and by
/// the guest at a restart of the application: one that hangs leaves time for another.
pub const READINESS_CHECK_BOUND: Duration = Duration::from_secs(5);

/// The shortest gap between the node's connect attempts.
pub const MIN_RETRY_GAP: Duration = Duration::from_millis(1);

/// The longest gap between the node's connect attempts.
pub const MAX_RETRY_GAP: Duration = Duration::from_millis(2);

/// The longest gap for a guest whose agent is a service of a system that boots itself: its boot
/// takes tens of seconds, and each attempt wakes the VMM. It is also the gap before a request to
/// bind the service is sent again.
pub const SERVICE_RETRY_GAP: Duration = Duration::from_millis(100);

/// The gaps between the attempts of a probe of a guest that runs already: nobody waits for its
/// first millisecond, and each attempt wakes the VMM of a guest whose agent may be gone.
pub const PROBE_RETRY_GAPS: (Duration, Duration) =
    (Duration::from_millis(10), Duration::from_millis(500));

/// The gap before the next attempt of a probe: half of the time already waited, within
/// [`PROBE_RETRY_GAPS`].
pub fn probe_retry_gap(waited: Duration) -> Duration {
    (waited / 2).clamp(PROBE_RETRY_GAPS.0, PROBE_RETRY_GAPS.1)
}

/// The gap before the next connect attempt: one eighth of the time already waited, between 1 ms
/// and `longest`.
pub fn retry_gap(waited: Duration, longest: Duration) -> Duration {
    (waited / 8).clamp(MIN_RETRY_GAP, longest.max(MIN_RETRY_GAP))
}

impl IdleReclaim {
    /// The caches' least growth that is worth a reclaim, where the caller names none.
    pub const MIN_GROWTH_MIB: u32 = 32;

    /// The most CPU a resting workload uses, where the caller names none.
    pub const MAX_CPU_MILLICORES: u32 = 50;

    /// The guest never reclaims by itself, whatever it was told before.
    pub const OFF: IdleReclaim = IdleReclaim {
        after_secs: 0,
        min_growth_mib: Self::MIN_GROWTH_MIB,
        max_cpu_millicores: Self::MAX_CPU_MILLICORES,
    };
}

impl Hello {
    /// The hello of a fresh boot: this build's wire, no seed.
    pub fn fresh() -> Hello {
        Hello {
            wire: GuestWireVersion::CURRENT,
            restore: None,
            reclaim_min_age_ms: None,
            trim_free_lists_secs: None,
            idle_reclaim: None,
        }
    }

    /// The hello of a restore: this build's wire and the restore's seed, with a best-effort
    /// guest's reclaim age.
    pub fn restore(seed: RestoreSeed, reclaim_min_age_ms: Option<u64>) -> Hello {
        Hello {
            wire: GuestWireVersion::CURRENT,
            restore: Some(seed),
            reclaim_min_age_ms,
            trim_free_lists_secs: None,
            idle_reclaim: None,
        }
    }

    /// This hello, which also says how often the guest empties its CPUs' free lists and when it
    /// gives back its caches. Each that is absent leaves the guest as it is.
    pub fn resting(
        self,
        trim_free_lists_secs: Option<u32>,
        idle_reclaim: Option<IdleReclaim>,
    ) -> Hello {
        Hello {
            trim_free_lists_secs,
            idle_reclaim,
            ..self
        }
    }

    /// The least wire an agent speaks to read this hello: it is closed, so an older agent
    /// refuses a field it does not know.
    pub fn required_wire(&self) -> GuestWireVersion {
        if self.trim_free_lists_secs.is_some() || self.idle_reclaim.is_some() {
            GuestWireVersion::RESTING_SETTINGS
        } else {
            GuestWireVersion { major: 1, minor: 0 }
        }
    }
}

impl Ready {
    /// Whether this answer took the seed `hello` carries: a hello without a seed asks nothing,
    /// and one with a seed needs `Ready` to name its machine ID.
    pub fn took_seed_of(&self, hello: &Hello) -> bool {
        match &hello.restore {
            None => true,
            Some(seed) => self.restored.as_deref() == Some(seed.machine_id.as_str()),
        }
    }

    /// The first way this answer differs from what the guest's specification lays out, or none.
    pub fn refusal(&self, expected: &ReadyExpectation) -> Option<String> {
        if let Some(root) = &expected.root
            && let Some(reason) = root.refusal(&self.rootfs)
        {
            return Some(format!(
                "the root evidence differs from the specification: {reason}"
            ));
        }
        if let Some(restore) = &expected.restored
            && self.restored.as_ref() != Some(restore)
        {
            return Some(format!(
                "its service is bound to restore `{}`, not to `{restore}`",
                self.restored.as_deref().unwrap_or("none")
            ));
        }
        if expected.generation_device && self.vm_generation_device != Some(true) {
            return Some(
                "the guest's kernel binds no VM generation device: guests restored from one \
                 capture would draw the same random numbers"
                    .to_owned(),
            );
        }
        None
    }
}

/// What a guest's `Ready` must show of it, from its specification. The default requires nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadyExpectation {
    /// The root the guest stands on; none is not compared.
    pub root: Option<RootExpectation>,
    /// Whether the guest's kernel must bind a VM generation device.
    pub generation_device: bool,
    /// The restore that the guest's service must be bound to; none is not compared. A guest that
    /// takes a seed is held to the one its hello carried.
    pub restored: Option<String>,
}

/// The root a guest's specification lays out. Devices are named as the guest names them,
/// without `/dev/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootExpectation {
    pub transport: RootfsTransport,
    /// The device the root is mounted from; none is not compared.
    pub device: Option<String>,
    /// The volume of a disk that the guest's own system made; none is not compared.
    pub volume: Option<VolumeExpectation>,
    /// Whether the root is writable; none is not compared.
    pub writable: Option<bool>,
    pub dax: bool,
    pub lower: LowerExpectation,
}

/// A volume that the guest's system chose by itself, of a disk that the specification only names
/// as a whole: it says which volume the guest runs on, and not a recovery one or another disk's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VolumeExpectation {
    pub filesystem: &'static str,
    /// What the volume's name begins with: the rest changes from one start to the next.
    pub source_prefix: &'static str,
}

/// The lower an overlay root stands on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LowerExpectation {
    /// The specification attaches none.
    Absent,
    /// Not compared: the guest runs its own root above it.
    Unreported,
    /// The mounted EROFS image and the images it reads its layers from, in order.
    Present {
        device: String,
        devices: Vec<String>,
        dax: bool,
    },
}

impl RootExpectation {
    /// The first field of `actual` that differs from this, or none.
    pub fn refusal(&self, actual: &RootfsState) -> Option<String> {
        if actual.transport != self.transport {
            return Some(format!(
                "transport is {}, and the specification lays out {}",
                actual.transport.as_str(),
                self.transport.as_str()
            ));
        }
        if let Some(device) = &self.device
            && actual.device != *device
        {
            return Some(format!(
                "device is {}, and the specification lays out {device}",
                actual.device
            ));
        }
        if let Some(volume) = self.volume {
            if actual.filesystem != volume.filesystem {
                return Some(format!(
                    "filesystem is `{}`, and the guest's system runs on {}",
                    actual.filesystem, volume.filesystem
                ));
            }
            if !actual.source.starts_with(volume.source_prefix) {
                return Some(format!(
                    "source is `{}`, and the volumes of the guest's system begin with {}",
                    actual.source, volume.source_prefix
                ));
            }
        }
        if let Some(writable) = self.writable
            && actual.read_only == writable
        {
            return Some(format!(
                "read_only is {}, and the specification lays out a {} root",
                actual.read_only,
                if writable { "writable" } else { "read-only" }
            ));
        }
        if actual.dax != self.dax {
            return Some(format!(
                "dax is {}, and the specification lays out {}",
                actual.dax, self.dax
            ));
        }
        match (&self.lower, &actual.lower) {
            (LowerExpectation::Unreported, _) | (LowerExpectation::Absent, None) => None,
            (LowerExpectation::Absent, Some(lower)) => Some(format!(
                "lower is {}, and the specification attaches none",
                lower.device
            )),
            (LowerExpectation::Present { .. }, None) => {
                Some(format!("no lower under a {} root", actual.filesystem))
            }
            (
                LowerExpectation::Present {
                    device,
                    devices,
                    dax,
                },
                Some(lower),
            ) => lower_refusal(device, devices, *dax, lower),
        }
    }
}

fn lower_refusal(
    device: &str,
    devices: &[String],
    dax: bool,
    lower: &RootfsLowerState,
) -> Option<String> {
    if lower.filesystem != "erofs" {
        return Some(format!(
            "the lower's filesystem is {}, and the specification lays out erofs",
            lower.filesystem
        ));
    }
    if !lower.read_only {
        return Some(
            "the lower is writable, and the specification lays out a read-only one".to_owned(),
        );
    }
    if lower.device != device {
        return Some(format!(
            "the lower's device is {}, and the specification lays out {device}",
            lower.device
        ));
    }
    if lower.devices != devices {
        return Some(format!(
            "the lower's layer devices are [{}], and the specification lays out [{}]",
            lower.devices.join(","),
            devices.join(",")
        ));
    }
    if lower.dax != dax {
        return Some(format!(
            "the lower's dax is {}, and the specification lays out {dax}",
            lower.dax
        ));
    }
    None
}

#[cfg(test)]
#[path = "handshake.test.rs"]
mod tests;

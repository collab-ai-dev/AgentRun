//! Capture eligibility of a sandbox with live mounts. A create that names a live mount names its
//! `live_fs` capture policy; the first rule that matches decides each capture, and a refusal is
//! a `409 not_capturable` that names its reason before any side effect.

use std::fmt;

use agentrun_domain::MountAccess;
use serde::{Deserialize, Serialize};

use crate::declaration::MountSet;
use crate::error::{MountError, NotCapturableRefusalSnafu, Result, invalid};

/// The most holders a busy refusal names.
pub const MAX_NAMED_HOLDERS: usize = 8;

/// The capture policy of a sandbox's live mounts (`live_fs.capture`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveFsCapture {
    /// No capture of the sandbox.
    NoCapture,
    /// The agent unmounts each live mount strictly before the network closes.
    DetachOnPause,
    /// The guest keeps its mounts in the capture and mounts them again at the resume.
    RemountOnResume,
}

impl LiveFsCapture {
    /// The policy's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            LiveFsCapture::NoCapture => "no_capture",
            LiveFsCapture::DetachOnPause => "detach_on_pause",
            LiveFsCapture::RemountOnResume => "remount_on_resume",
        }
    }
}

/// A capture of a running or paused sandbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CaptureKind {
    /// A pause a user asked.
    UserPause,
    /// A pause of an idle sandbox.
    IdlePause,
    /// The pause of an expiry with `on_expiry: pause`.
    ExpiryPause,
    /// A replica round.
    ReplicaRound,
    /// A move of a running sandbox.
    RunningMove,
    /// A move of a paused sandbox.
    PausedMove,
    /// An archive of a paused sandbox.
    Archive,
    /// A template publication from the sandbox.
    TemplatePublication,
    /// A fork of the sandbox.
    Fork,
    /// A snapshot or checkpoint a user asked of a running sandbox.
    Snapshot,
}

impl CaptureKind {
    /// Whether no user is present: an idle or expiry pause, a replica round, a running move.
    pub const fn unattended(self) -> bool {
        matches!(
            self,
            CaptureKind::IdlePause
                | CaptureKind::ExpiryPause
                | CaptureKind::ReplicaRound
                | CaptureKind::RunningMove
        )
    }

    /// Whether the capture moves the sandbox to another node.
    pub const fn moves(self) -> bool {
        matches!(self, CaptureKind::RunningMove | CaptureKind::PausedMove)
    }
}

/// Why a capture is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotCapturableReason {
    /// The policy is `no_capture`.
    LiveFsNoCapture,
    /// No user is present and the policy is not `remount_on_resume`.
    LiveFsUnattended,
    /// A template publication.
    LiveFsTemplate,
    /// A fork of a sandbox with an `exclusive` writable live mount.
    LiveFsExclusive,
    /// A move of a sandbox whose mount lives on this node alone.
    LiveFsNodeLocal,
    /// A guest process holds a live mount.
    LiveFsBusy,
}

impl NotCapturableReason {
    /// The reason's text, as the refusal names it.
    pub const fn as_str(self) -> &'static str {
        match self {
            NotCapturableReason::LiveFsNoCapture => "live_fs_no_capture",
            NotCapturableReason::LiveFsUnattended => "live_fs_unattended",
            NotCapturableReason::LiveFsTemplate => "live_fs_template",
            NotCapturableReason::LiveFsExclusive => "live_fs_exclusive",
            NotCapturableReason::LiveFsNodeLocal => "live_fs_node_local",
            NotCapturableReason::LiveFsBusy => "live_fs_busy",
        }
    }

    /// Whether a holder makes the refusal: the same request may succeed later.
    pub const fn is_busy(self) -> bool {
        matches!(self, NotCapturableReason::LiveFsBusy)
    }
}

impl fmt::Display for NotCapturableReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A refused capture: its reason, and for a busy mount up to eight of the holders.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NotCapturable {
    reason: NotCapturableReason,
    holders: Vec<String>,
}

impl NotCapturable {
    /// A refusal for `reason`.
    pub fn new(reason: NotCapturableReason) -> Self {
        NotCapturable {
            reason,
            holders: Vec::new(),
        }
    }

    /// A busy refusal naming up to eight holders.
    pub fn busy(holders: impl IntoIterator<Item = String>) -> Self {
        NotCapturable {
            reason: NotCapturableReason::LiveFsBusy,
            holders: holders.into_iter().take(MAX_NAMED_HOLDERS).collect(),
        }
    }

    /// The reason.
    pub const fn reason(&self) -> NotCapturableReason {
        self.reason
    }

    /// The holders a busy refusal names.
    pub fn holders(&self) -> &[String] {
        &self.holders
    }
}

impl fmt::Display for NotCapturable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason.as_str())?;
        if !self.holders.is_empty() {
            write!(f, " (held by {})", self.holders.join(", "))?;
        }
        Ok(())
    }
}

impl From<NotCapturable> for MountError {
    fn from(refusal: NotCapturable) -> Self {
        NotCapturableRefusalSnafu { refusal }.build()
    }
}

/// What the eligibility rules need of one live mount.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LiveMountFacts {
    pub access: MountAccess,
    /// Whether the mount's provider keeps its volumes on this node alone.
    pub node_local: bool,
}

/// A capture's verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// The capture may run.
    Allowed,
    /// The capture may run once no guest process holds a live mount; a holder refuses it as
    /// `live_fs_busy`.
    AllowedOnceUnheld,
    /// The capture is refused.
    Refused(NotCapturableReason),
}

/// The verdict of a capture of a sandbox whose live mounts are `mounts` under `policy`. A
/// sandbox with no live mount is always allowed.
pub fn verdict(policy: LiveFsCapture, mounts: &[LiveMountFacts], capture: CaptureKind) -> Verdict {
    use NotCapturableReason as R;
    if mounts.is_empty() {
        return Verdict::Allowed;
    }
    if policy == LiveFsCapture::NoCapture {
        return Verdict::Refused(R::LiveFsNoCapture);
    }
    if capture.unattended() && policy != LiveFsCapture::RemountOnResume {
        return Verdict::Refused(R::LiveFsUnattended);
    }
    if capture == CaptureKind::TemplatePublication {
        return Verdict::Refused(R::LiveFsTemplate);
    }
    if capture == CaptureKind::Fork && mounts.iter().any(|m| m.access == MountAccess::Exclusive) {
        return Verdict::Refused(R::LiveFsExclusive);
    }
    if capture.moves() && mounts.iter().any(|m| m.node_local) {
        return Verdict::Refused(R::LiveFsNodeLocal);
    }
    if matches!(capture, CaptureKind::Archive | CaptureKind::PausedMove)
        || policy == LiveFsCapture::RemountOnResume
    {
        return Verdict::Allowed;
    }
    Verdict::AllowedOnceUnheld
}

/// The verdict as a result: a refusal is `not_capturable` naming its reason.
pub fn check_capture(
    policy: LiveFsCapture,
    mounts: &[LiveMountFacts],
    capture: CaptureKind,
) -> Result<Verdict> {
    match verdict(policy, mounts, capture) {
        Verdict::Refused(reason) => Err(NotCapturable::new(reason).into()),
        verdict => Ok(verdict),
    }
}

/// The checks of a create, before any side effect: a live mount needs a policy and a policy a
/// live mount (`invalid`); `on_expiry: pause` and a replication period are refused where the
/// verdict of their capture refuses, and `remount_on_resume` also refuses a replication period.
pub fn check_create(
    set: &MountSet,
    policy: Option<LiveFsCapture>,
    node_local: &dyn Fn(&agentrun_domain::ProviderName) -> bool,
    on_expiry_pause: bool,
    replication: bool,
) -> Result<()> {
    let facts = live_facts(set, node_local);
    let policy = match (facts.is_empty(), policy) {
        (true, None) => return Ok(()),
        (true, Some(_)) => return invalid("live_fs", "a capture policy without a live mount"),
        (false, None) => return invalid("live_fs", "a live mount without a capture policy"),
        (false, Some(policy)) => policy,
    };
    if on_expiry_pause {
        check_capture(policy, &facts, CaptureKind::ExpiryPause)?;
    }
    if replication {
        check_capture(policy, &facts, CaptureKind::ReplicaRound)?;
        if policy == LiveFsCapture::RemountOnResume {
            return Err(NotCapturable::new(NotCapturableReason::LiveFsUnattended).into());
        }
    }
    Ok(())
}

/// The facts of a set's live mounts.
pub fn live_facts(
    set: &MountSet,
    node_local: &dyn Fn(&agentrun_domain::ProviderName) -> bool,
) -> Vec<LiveMountFacts> {
    set.live()
        .filter_map(|declaration| declaration.live())
        .map(|live| LiveMountFacts {
            access: live.access,
            node_local: node_local(&live.provider),
        })
        .collect()
}

#[cfg(test)]
#[path = "capture.test.rs"]
mod tests;

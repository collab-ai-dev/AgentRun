//! Fault injection: each fault fails the next call of its kind (for one VM, or any), with the
//! disposition and the state the real backends' failure tables give.

use agentrun_error::Disposition;
use agentrun_identity::BackendId;

/// A fault the simulated backend injects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// A start (create or restore) cannot take or spawn a process: `not_applied`, retryable,
    /// nothing started.
    SpawnFails,
    /// The VMM is killed during a start. The driver removes the run directory and answers
    /// `not_applied`; where the directory stays, `gone`.
    VmmKilledDuringStart { run_dir_stays: bool },
    /// A start's request fails and the process survives the kill: `indeterminate`; the process
    /// and its run directory remain for discovery.
    StartSurvivesKill,
    /// The started VM's agent accepts connections and never answers the hello.
    AgentNeverHello,
    /// A pause request fails. The driver reads the VM's state: `still_running` when it reports
    /// running, else `indeterminate`.
    PauseFails { reports_running: bool },
    /// A capture (snapshot, checkpoint, held checkpoint) fails with this disposition, and the
    /// VM is left as that disposition says.
    CaptureFails(Disposition),
    /// The end of a VM cannot send `SIGKILL`: `indeterminate`, and the VM stays as it is.
    SignalFails,
    /// A held VM cannot take its pages back: `not_applied`, and it does not run.
    ResumeHeldFails,
    /// A resize fails before the cap moved (`not_applied`) or after (`indeterminate`).
    ResizeFails { after_cap_moved: bool },
    /// The VMM survives `SIGKILL`: a kill answers `still_running` and keeps the VM registered.
    KillSurvives,
    /// A round fails. `not_applied`: the harvest was refused and nothing was taken.
    /// `indeterminate`: the harvest's answer never came; the VM takes no later round, and the
    /// next exchange of its dirty record settles it first. Any other: the harvest stood and the
    /// copy failed; the set stays in the journal and the rounds end as failed.
    RoundFails(Disposition),
    /// A give back of the rounds is refused (`not_applied`): the journal is kept.
    GiveBackFails,
    /// A root cut is refused before the guest's disk is touched (`not_applied`).
    CutFails,
    /// In a cut of several disks, the cut of a disk after the first is refused: the cuts before
    /// it stand, and the call answers `indeterminate`.
    LaterCutFails,
    /// The stop of the vCPUs that a cut of several disks holds answers an error, and the guest
    /// may be stopped all the same.
    CutStopFails,
    /// One try of the resume after such a stop fails. Armed three times, the guest stays
    /// stopped.
    CutResumeFails,
    /// A shed of the guest's free pages fails with this disposition.
    ShedFails(Disposition),
    /// The look at the run directories fails: `not_applied`.
    DiscoverFails,
    /// A discovered VMM does not answer its API: its adoption fails with an error that proves
    /// nothing. One that is adopted to be ended is not asked.
    AdoptUnanswered,
}

impl Fault {
    /// The calls a fault applies to.
    pub(crate) fn applies_to(self, call: Call) -> bool {
        match self {
            Fault::SpawnFails
            | Fault::VmmKilledDuringStart { .. }
            | Fault::StartSurvivesKill
            | Fault::AgentNeverHello => call == Call::Start,
            Fault::PauseFails { .. } => call == Call::Suspend,
            Fault::CaptureFails(_) => call == Call::Capture,
            Fault::SignalFails => call == Call::Signal,
            Fault::ResumeHeldFails => call == Call::ResumeHeld,
            Fault::ResizeFails { .. } => call == Call::Resize,
            Fault::KillSurvives => call == Call::Kill,
            Fault::RoundFails(_) => call == Call::Round,
            Fault::GiveBackFails => call == Call::GiveBack,
            Fault::CutFails => call == Call::Cut,
            Fault::LaterCutFails => call == Call::LaterCut,
            Fault::CutStopFails => call == Call::CutStop,
            Fault::CutResumeFails => call == Call::CutResume,
            Fault::ShedFails(_) => call == Call::Shed,
            Fault::DiscoverFails => call == Call::Discover,
            Fault::AdoptUnanswered => call == Call::Adopt,
        }
    }
}

/// The kinds of call a fault waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    Start,
    Suspend,
    Capture,
    Signal,
    ResumeHeld,
    Resize,
    Kill,
    Round,
    GiveBack,
    Cut,
    LaterCut,
    CutStop,
    CutResume,
    Shed,
    Discover,
    Adopt,
}

/// A fault and the VM it waits for (none: the next VM to make the call).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Armed {
    pub fault: Fault,
    pub vm: Option<BackendId>,
}

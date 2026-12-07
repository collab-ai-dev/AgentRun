//! The keepers of the remote process's backings, in the control process: every second a pass
//! asks the remote process who serves and which backings it holds, judges them by the
//! keepers' rules ([`agentrun_remote::Keeper`]) and ends each VM whose backing was lost
//! (`backing_lost`). The pass also closes the backings no running execution of the node holds:
//! the closes a crash or a lost answer left.
//!
//! A remote process that does not serve (down, hung, recovering, another major) has its guests
//! stalled, not lost: nothing is judged and nothing is closed.
//!
//! While it serves, the pass also tells it the manifests the node holds: the whole index to a
//! process not yet told, then the step of what was learned since.

use std::time::Duration;

use agentrun_identity::SandboxId;
use agentrun_node::Engine;
use agentrun_node::subsystems::RemoteChannel;
use agentrun_node_channel::remote::v1 as wire;
use agentrun_remote::keeper::{EndReason, KeeperSettings, Observed, ProcessState};
use agentrun_remote::{BackingKey, BackingKind, Keeper};
use agentrun_vmm_driver::Driver;
use tokio_util::sync::CancellationToken;

/// How often the keepers pass.
pub const KEEPER_EVERY: Duration = Duration::from_secs(1);

/// What one pass did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeeperPass {
    /// Whether the remote process served: nothing is judged otherwise.
    pub serving: bool,
    /// The runs ended, and why.
    pub ended: Vec<(SandboxId, u64, EndReason)>,
    /// The backings closed that no running execution holds.
    pub closed: Vec<(BackingKind, SandboxId, u64)>,
    /// The held manifests told, where the pass told any.
    pub told_held: Option<usize>,
}

/// The keepers: their memory across passes and the channel they ask.
#[derive(Debug)]
pub struct BackingKeepers {
    channel: RemoteChannel,
    keeper: Keeper,
}

fn kind_of(kind: i32) -> Option<BackingKind> {
    match wire::BackingKind::try_from(kind) {
        Ok(wire::BackingKind::Memory) => Some(BackingKind::Memory),
        Ok(wire::BackingKind::Rootfs) => Some(BackingKind::Rootfs),
        _ => None,
    }
}

fn wire_kind(kind: BackingKind) -> wire::BackingKind {
    match kind {
        BackingKind::Memory => wire::BackingKind::Memory,
        BackingKind::Rootfs => wire::BackingKind::Rootfs,
    }
}

impl BackingKeepers {
    /// Keepers asking the remote process at `channel`, judging by `settings`.
    pub fn new(channel: RemoteChannel, settings: KeeperSettings) -> Self {
        BackingKeepers {
            channel,
            keeper: Keeper::new(settings),
        }
    }

    /// One pass over `engine`'s runs at `now`. Blocking.
    pub fn pass<D: Driver + 'static>(
        &mut self,
        engine: &Engine<D>,
        now: tokio::time::Instant,
    ) -> KeeperPass {
        let mut report = KeeperPass::default();
        let process = match self.channel.hello() {
            Ok(status) if status.phase == wire::Phase::Serving as i32 => ProcessState::Serving {
                pid: status.pid,
                start_time: status.start_time,
            },
            _ => ProcessState::NotServing,
        };
        let listed = match process {
            ProcessState::Serving { .. } => self.channel.list().unwrap_or_default(),
            ProcessState::NotServing => Vec::new(),
        };
        report.serving = matches!(process, ProcessState::Serving { .. });
        if let ProcessState::Serving { pid, start_time } = process
            && let Some(update) = engine.held_update((pid, start_time))
        {
            let entries = update.learned.len();
            let replace = update.replace;
            match self.channel.held_manifests(update) {
                Ok(position) => {
                    tracing::debug!(
                        entries,
                        replace,
                        epoch = position.epoch,
                        seq = position.seq,
                        "the held manifests are told"
                    );
                    engine.held_answered(Some((position.epoch, position.seq)));
                }
                Err(error) => {
                    tracing::warn!(%error, "the held manifests were not told");
                    engine.held_answered(None);
                }
            }
            report.told_held = Some(entries);
        }
        // Each backing of a running execution of the node is judged; every other is closed.
        let mut observed = Vec::new();
        for summary in &listed {
            let (Some(kind), Ok(sandbox)) =
                (kind_of(summary.kind), SandboxId::parse(&summary.sandbox))
            else {
                continue;
            };
            // A start or a restore holds its backings before its row runs: its VM may run on
            // them already.
            let held = engine.holds_backings(sandbox, summary.execution);
            if held {
                observed.push(Observed {
                    key: BackingKey {
                        kind,
                        sandbox,
                        execution: summary.execution,
                    },
                    ended: summary.ended,
                    served: true,
                    // The kernel's count of requests in flight is not read here: a device that
                    // fails ends its backing, which the list says.
                    in_flight: 0,
                });
            } else if report.serving {
                match self.channel.close(
                    wire_kind(kind),
                    sandbox,
                    summary.execution,
                    Some(summary.backing),
                ) {
                    Ok(()) => report.closed.push((kind, sandbox, summary.execution)),
                    Err(error) => {
                        tracing::warn!(%sandbox, execution = summary.execution, %error, "an unheld backing was not closed");
                    }
                }
            }
        }
        for (key, reason) in self.keeper.pass(now, process, &observed, |_| None) {
            match engine.end_lost_backing(key.sandbox, key.execution) {
                Ok(true) => report.ended.push((key.sandbox, key.execution, reason)),
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(sandbox = %key.sandbox, execution = key.execution, %error, "a run whose backing was lost did not end");
                }
            }
        }
        report
    }
}

/// Runs the keepers every [`KEEPER_EVERY`] until `stop`, each pass on a blocking thread.
pub async fn keep<D: Driver + 'static>(
    mut keepers: BackingKeepers,
    engine: Engine<D>,
    stop: CancellationToken,
) {
    let mut tick = tokio::time::interval(KEEPER_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            () = stop.cancelled() => return,
        }
        let now = tokio::time::Instant::now();
        let engine = engine.clone();
        let passed = tokio::task::spawn_blocking(move || {
            let report = keepers.pass(&engine, now);
            (keepers, report)
        })
        .await;
        match passed {
            Ok((back, report)) => {
                keepers = back;
                for (sandbox, execution, reason) in report.ended {
                    tracing::warn!(%sandbox, execution, ?reason, "a keeper ended a run");
                }
            }
            Err(error) => {
                tracing::error!(%error, "a keeper pass failed; the keepers stop");
                return;
            }
        }
    }
}

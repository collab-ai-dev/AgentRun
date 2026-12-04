//! The choice of a process to end: the kernel's badness, the resident pages plus the OOM score
//! adjustment as a share of the limit.

/// The score adjustment that keeps a process from the kernel's OOM killer.
const ADJ_MIN: i32 = -1000;

/// One process a choice weighs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// Its process ID.
    pub pid: u32,
    /// Its resident pages.
    pub resident_pages: u64,
    /// Its `oom_score_adj`, -1,000 to 1,000.
    pub oom_score_adj: i32,
}

/// How a choice weighs processes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChoiceRule {
    /// The sentry's watch, as the kernel's `oom_badness`: a process with no resident page or at
    /// -1,000 is passed over; the highest score is the victim.
    Kernel,
    /// The agent's guard: never PID 1; a process that would free fewer pages than the margin is
    /// passed over; a process with a negative adjustment is taken only where no process without
    /// one is worth ending, and one at -1,000 last of all.
    Guard {
        /// The margin of the limit, in pages.
        margin_pages: u64,
    },
}

/// A choice in progress: feed it every candidate, then ask for the victim. It allocates
/// nothing.
#[derive(Clone, Copy, Debug)]
pub struct Choice {
    rule: ChoiceRule,
    unit: i64,
    best: Option<(u8, i64, Candidate)>,
}

impl Choice {
    /// A choice that weighs against a limit of `limit_pages`.
    pub fn new(rule: ChoiceRule, limit_pages: u64) -> Choice {
        Choice {
            rule,
            unit: i64::try_from(limit_pages / 1000).unwrap_or(i64::MAX),
            best: None,
        }
    }

    /// Weighs one candidate.
    pub fn consider(&mut self, candidate: Candidate) {
        let Some(tier) = self.tier(candidate) else {
            return;
        };
        let pages = i64::try_from(candidate.resident_pages).unwrap_or(i64::MAX);
        let score =
            pages.saturating_add(i64::from(candidate.oom_score_adj).saturating_mul(self.unit));
        let better = match self.best {
            None => true,
            Some((best_tier, best_score, _)) => {
                tier < best_tier || (tier == best_tier && score > best_score)
            }
        };
        if better {
            self.best = Some((tier, score, candidate));
        }
    }

    /// The process to end, if any is worth ending.
    pub fn victim(&self) -> Option<Candidate> {
        self.best.map(|(_, _, candidate)| candidate)
    }

    /// The candidate's tier (lower is taken first), or `None` where it is passed over.
    fn tier(&self, candidate: Candidate) -> Option<u8> {
        if candidate.resident_pages == 0 {
            return None;
        }
        match self.rule {
            ChoiceRule::Kernel => (candidate.oom_score_adj != ADJ_MIN).then_some(0),
            ChoiceRule::Guard { margin_pages } => {
                if candidate.pid == 1 || candidate.resident_pages < margin_pages {
                    None
                } else if candidate.oom_score_adj >= 0 {
                    Some(0)
                } else if candidate.oom_score_adj > ADJ_MIN {
                    Some(1)
                } else {
                    Some(2)
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "choice.test.rs"]
mod tests;

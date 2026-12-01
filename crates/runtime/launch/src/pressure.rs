//! Host pressure: a measurement, the worst of three readings (the ledger, host memory, disk),
//! on four levels, with the hysteresis that keeps a host at a boundary from flapping, and the
//! host memory the node reports in sixty-fourths.
//!
//! Pressure ranks a node and never fences it: it refuses only what each level names.

use agentrun_domain::SandboxClass;
use agentrun_scheduling::PressureLevel;

use crate::charge::MIB;
use crate::error::{Result, invalid};
use crate::host_memory::MemoryReading;
use crate::refusal::Refusal;

/// Millionths: the scale of every ratio here.
pub const PPM: u64 = 1_000_000;

/// How far below a threshold a reading must fall for its level to fall: 0.02 of the host or the
/// filesystem.
pub const FALL_MARGIN_PPM: u64 = 20_000;

/// The steps host memory is reported in.
pub const MEMORY_REPORT_STEPS: u64 = 64;

/// The thresholds of the memory and disk readings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PressureThresholds {
    /// `capacity.memory.elevated_used_ratio`, in millionths.
    pub memory_elevated_used_ppm: u64,
    /// `capacity.memory.elevated_stall_percent`, in hundredths of a percent.
    pub memory_elevated_stall_centipercent: u32,
    /// `capacity.memory.high_used_ratio`, in millionths.
    pub memory_high_used_ppm: u64,
    /// `capacity.memory.min_available_mib`: below it memory is critical.
    pub memory_min_available_mib: u64,
    /// `capacity.disk.evict_above`, in millionths.
    pub disk_evict_above_ppm: u64,
    /// `capacity.disk.high_above`, in millionths.
    pub disk_high_above_ppm: u64,
    /// `capacity.disk.refuse_above`, in millionths.
    pub disk_refuse_above_ppm: u64,
}

impl Default for PressureThresholds {
    fn default() -> Self {
        PressureThresholds {
            memory_elevated_used_ppm: 850_000,
            memory_elevated_stall_centipercent: 1_000,
            memory_high_used_ppm: 950_000,
            memory_min_available_mib: 1_024,
            disk_evict_above_ppm: 850_000,
            disk_high_above_ppm: 900_000,
            disk_refuse_above_ppm: 950_000,
        }
    }
}

impl PressureThresholds {
    /// Checks the order of the thresholds: `0 < elevated < high <= 1` for memory, a stall in
    /// (0, 100] %, a floor above 0, and `0 < evict_above <= high_above <= refuse_above <= 1`.
    pub fn validate(&self) -> Result<()> {
        if self.memory_elevated_used_ppm == 0
            || self.memory_elevated_used_ppm >= self.memory_high_used_ppm
            || self.memory_high_used_ppm > PPM
        {
            return invalid(
                "memory used ratios",
                "0 < elevated_used_ratio < high_used_ratio <= 1",
            );
        }
        if self.memory_elevated_stall_centipercent == 0
            || self.memory_elevated_stall_centipercent > 10_000
        {
            return invalid("elevated_stall_percent", "in (0, 100]");
        }
        if self.memory_min_available_mib == 0 {
            return invalid("min_available_mib", "above 0");
        }
        if self.disk_evict_above_ppm == 0
            || self.disk_evict_above_ppm > self.disk_high_above_ppm
            || self.disk_high_above_ppm > self.disk_refuse_above_ppm
            || self.disk_refuse_above_ppm > PPM
        {
            return invalid(
                "disk watermarks",
                "0 < evict_above <= high_above <= refuse_above <= 1",
            );
        }
        Ok(())
    }
}

/// A change of one reading's level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LevelChange {
    /// The level before the reading.
    pub before: PressureLevel,
    /// The level after it.
    pub after: PressureLevel,
}

impl LevelChange {
    /// The level the reading entered, if it rose. Freeing paused bytes is taken only on the
    /// level a reading enters, never on a level held.
    pub fn entered(&self) -> Option<PressureLevel> {
        (self.after > self.before).then_some(self.after)
    }
}

/// What an admission adds, as pressure judges it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Addition {
    /// A start (create, restore, resume) of a sandbox of this class.
    Start(SandboxClass),
    /// A warm stock build.
    WarmBuild,
    /// A resize that grows a sandbox.
    Grow,
    /// A take of running stock: it needs no VM capacity admission and works at any pressure.
    TakeRunningStock,
}

/// The host's pressure: the level of each reading, and the reported host memory step.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HostPressure {
    thresholds: PressureThresholds,
    ledger: PressureLevel,
    memory: PressureLevel,
    disk: PressureLevel,
    memory_step: Option<u64>,
}

impl HostPressure {
    /// Pressure at `normal` on every reading.
    pub fn new(thresholds: PressureThresholds) -> Result<Self> {
        thresholds.validate()?;
        Ok(HostPressure {
            thresholds,
            ledger: PressureLevel::Normal,
            memory: PressureLevel::Normal,
            disk: PressureLevel::Normal,
            memory_step: None,
        })
    }

    /// The thresholds.
    pub const fn thresholds(&self) -> &PressureThresholds {
        &self.thresholds
    }

    /// The node's pressure: the worst of its readings.
    pub fn level(&self) -> PressureLevel {
        self.ledger.max(self.memory).max(self.disk)
    }

    /// The ledger's reading.
    pub const fn ledger_level(&self) -> PressureLevel {
        self.ledger
    }

    /// The host memory reading.
    pub const fn memory_level(&self) -> PressureLevel {
        self.memory
    }

    /// The disk reading.
    pub const fn disk_level(&self) -> PressureLevel {
        self.disk
    }

    /// The ledger's reading: critical while any ceiling is reached, normal otherwise.
    pub fn observe_ledger(&mut self, any_ceiling_reached: bool) -> LevelChange {
        let before = self.ledger;
        self.ledger = if any_ceiling_reached {
            PressureLevel::Critical
        } else {
            PressureLevel::Normal
        };
        LevelChange {
            before,
            after: self.ledger,
        }
    }

    /// A host memory reading: elevated at the elevated used ratio or the stall threshold, high
    /// at the high used ratio, critical with available memory below the floor. A level falls
    /// only once used memory is 0.02 of the host below the thresholds it leaves, the stall below
    /// half its threshold, and available memory 0.02 of the host above the floor.
    pub fn observe_memory(&mut self, reading: &MemoryReading) -> LevelChange {
        let t = &self.thresholds;
        let used = reading.used_ppm();
        let stall = reading.stall_centipercent;
        let floor = t.memory_min_available_mib.saturating_mul(MIB);
        let margin_bytes = u64::try_from(
            u128::from(reading.total_bytes) * u128::from(FALL_MARGIN_PPM) / u128::from(PPM),
        )
        .unwrap_or(u64::MAX);

        let enter = if reading.available_bytes < floor {
            PressureLevel::Critical
        } else if used >= t.memory_high_used_ppm {
            PressureLevel::High
        } else if used >= t.memory_elevated_used_ppm
            || stall >= t.memory_elevated_stall_centipercent
        {
            PressureLevel::Elevated
        } else {
            PressureLevel::Normal
        };
        let stay = if reading.available_bytes < floor.saturating_add(margin_bytes) {
            PressureLevel::Critical
        } else if used + FALL_MARGIN_PPM > t.memory_high_used_ppm {
            PressureLevel::High
        } else if used + FALL_MARGIN_PPM > t.memory_elevated_used_ppm
            || stall >= t.memory_elevated_stall_centipercent.div_ceil(2)
        {
            PressureLevel::Elevated
        } else {
            PressureLevel::Normal
        };
        let before = self.memory;
        self.memory = enter.max(before.min(stay));
        self.observe_memory_step(reading);
        LevelChange {
            before,
            after: self.memory,
        }
    }

    /// A disk reading, the used share of the fullest filesystem of node data after the guard's
    /// eviction: elevated above `evict_above`, high above `high_above`, critical above
    /// `refuse_above`. A level falls only once the reading is 0.02 of the filesystem below the
    /// thresholds it leaves.
    pub fn observe_disk(&mut self, used_ppm: u64) -> LevelChange {
        let t = &self.thresholds;
        let level_of = |used: u64| {
            if used > t.disk_refuse_above_ppm {
                PressureLevel::Critical
            } else if used > t.disk_high_above_ppm {
                PressureLevel::High
            } else if used > t.disk_evict_above_ppm {
                PressureLevel::Elevated
            } else {
                PressureLevel::Normal
            }
        };
        let enter = level_of(used_ppm);
        // A level holds while the reading is less than the margin below its threshold.
        let stay = level_of(used_ppm.saturating_add(FALL_MARGIN_PPM));
        let before = self.disk;
        self.disk = enter.max(before.min(stay));
        LevelChange {
            before,
            after: self.disk,
        }
    }

    fn observe_memory_step(&mut self, reading: &MemoryReading) {
        let used = reading.used_ppm().min(PPM);
        let step_ppm = PPM / MEMORY_REPORT_STEPS;
        let fresh = (used * MEMORY_REPORT_STEPS / PPM).min(MEMORY_REPORT_STEPS);
        self.memory_step = Some(match self.memory_step {
            None => fresh,
            Some(step) => {
                // The middle of the step, in millionths: (step + 1/2) / 64.
                let middle = (2 * step + 1) * PPM / (2 * MEMORY_REPORT_STEPS);
                if used.abs_diff(middle) >= step_ppm {
                    fresh
                } else {
                    step
                }
            }
        });
    }

    /// The host memory the node reports: used memory in sixty-fourths of the host, moving a
    /// step only once a reading is a whole step from the middle of the step it reports.
    pub const fn memory_step(&self) -> Option<u64> {
        self.memory_step
    }

    /// The reported used memory in MiB: the step in sixty-fourths of `total_mib`.
    pub fn reported_used_mib(&self, total_mib: u64) -> Option<u64> {
        self.memory_step
            .map(|step| step.saturating_mul(total_mib) / MEMORY_REPORT_STEPS)
    }

    /// Whether the node's pressure lets `addition` through: elevated builds no warm stock, high
    /// also refuses best-effort starts, critical refuses every admission that adds; a grow is
    /// refused above normal; a take of running stock is never refused.
    pub fn admits(&self, addition: Addition) -> std::result::Result<(), Refusal> {
        let level = self.level();
        let refused = match addition {
            Addition::TakeRunningStock => false,
            Addition::Grow => level > PressureLevel::Normal,
            Addition::WarmBuild => level >= PressureLevel::Elevated,
            Addition::Start(SandboxClass::BestEffort) => level >= PressureLevel::High,
            Addition::Start(SandboxClass::LatencySensitive) => level >= PressureLevel::Critical,
        };
        if refused {
            return Err(Refusal::capacity(format!(
                "HOST_PRESSURE: the host is at {} pressure",
                level_text(level)
            )));
        }
        Ok(())
    }

    /// Whether idle warm stock is ended instead of probed: at high pressure.
    pub fn ends_idle_stock(&self) -> bool {
        self.level() >= PressureLevel::High
    }
}

/// The text of a level.
pub const fn level_text(level: PressureLevel) -> &'static str {
    match level {
        PressureLevel::Normal => "normal",
        PressureLevel::Elevated => "elevated",
        PressureLevel::High => "high",
        PressureLevel::Critical => "critical",
    }
}

#[cfg(test)]
#[path = "pressure.test.rs"]
mod tests;

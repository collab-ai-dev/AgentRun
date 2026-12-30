//! Host memory admission: every start that brings a guest's memory onto the host is admitted
//! against the host as measured, beside the capacity ledger.
//!
//! 1. A best-effort start is refused while the host is at high pressure.
//! 2. The start reserves `min(start_reserve, guest memory)` of the last reading's available
//!    memory above the floor, with one compare-and-swap; no room is retryable capacity.
//! 3. The reservation is held until the guest is ready, then until the reading after next; a
//!    start that fails gives it back at once; a guest that ends first gives it back when its VMM
//!    is reaped.
//!
//! An offer is checked without reserving; the create that redeems it reserves without being
//! refused. The sampler hands each reading to [`HostMemoryAdmission::record_reading`]; nothing
//! here reads the host.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_domain::SandboxClass;
use agentrun_scheduling::PressureLevel;
use parking_lot::Mutex;

use crate::charge::MIB;
use crate::error::{Result, invalid};
use crate::refusal::Refusal;

/// The detail prefix of a refusal for want of host memory.
pub const HOST_MEMORY_SHORT: &str = "HOST_MEMORY_SHORT";

/// One reading of the host's memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MemoryReading {
    /// `MemTotal`, in bytes.
    pub total_bytes: u64,
    /// `MemAvailable`, in bytes.
    pub available_bytes: u64,
    /// The `some avg10` memory stall, in hundredths of a percent.
    pub stall_centipercent: u32,
}

impl MemoryReading {
    /// Used memory, in millionths of the host: 0 for a reading with no total.
    pub fn used_ppm(&self) -> u64 {
        if self.total_bytes == 0 {
            return 0;
        }
        let used = self.total_bytes.saturating_sub(self.available_bytes);
        let ppm = u128::from(used) * 1_000_000 / u128::from(self.total_bytes);
        // At most a million.
        u64::try_from(ppm).unwrap_or(1_000_000)
    }
}

/// The settings of host memory admission.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HostMemorySettings {
    /// `capacity.memory.min_available_mib`: the floor no reservation goes below.
    pub min_available_mib: u64,
    /// `capacity.memory.start_reserve_mib`: the most one start reserves.
    pub start_reserve_mib: u64,
}

impl Default for HostMemorySettings {
    fn default() -> Self {
        HostMemorySettings {
            min_available_mib: 1_024,
            start_reserve_mib: 256,
        }
    }
}

/// Readings after the one current when a guest became ready, at which its reservation lapses:
/// the next reading may have been taken before the guest touched its memory; the one after is
/// surely after.
const LAPSE_AFTER_READINGS: u64 = 2;

/// A start's reservation of host memory. It is given back explicitly, at most once, however many
/// paths give it back.
#[derive(Debug)]
pub struct MemoryReservation {
    bytes: u64,
    cell: Arc<AtomicU64>,
}

impl MemoryReservation {
    /// The bytes reserved.
    pub const fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Whether the reservation is still held.
    pub fn is_held(&self) -> bool {
        self.cell.load(Ordering::Acquire) != 0
    }
}

#[derive(Debug)]
struct Pending {
    lapse_at: u64,
    cell: Arc<AtomicU64>,
}

/// Host memory admission: lock free on the start's path; a short lock only when a guest
/// becomes ready and when a reading lapses reservations.
#[derive(Debug)]
pub struct HostMemoryAdmission {
    settings: HostMemorySettings,
    available: AtomicU64,
    reserved: AtomicU64,
    readings: AtomicU64,
    pending: Mutex<Vec<Pending>>,
}

impl HostMemoryAdmission {
    /// Admission over the sampler's first reading.
    pub fn new(settings: HostMemorySettings, first: &MemoryReading) -> Result<Self> {
        if settings.min_available_mib == 0 {
            return invalid("min_available_mib", "above 0");
        }
        if settings.start_reserve_mib == 0 {
            return invalid("start_reserve_mib", "above 0");
        }
        Ok(HostMemoryAdmission {
            settings,
            available: AtomicU64::new(first.available_bytes),
            reserved: AtomicU64::new(0),
            readings: AtomicU64::new(1),
            pending: Mutex::new(Vec::new()),
        })
    }

    /// The settings.
    pub const fn settings(&self) -> &HostMemorySettings {
        &self.settings
    }

    /// The number of readings recorded, the first included.
    pub fn readings(&self) -> u64 {
        self.readings.load(Ordering::Acquire)
    }

    /// The available memory that the latest reading found.
    pub fn available_bytes(&self) -> u64 {
        self.available.load(Ordering::Acquire)
    }

    /// The bytes all held reservations hold.
    pub fn reserved_bytes(&self) -> u64 {
        self.reserved.load(Ordering::Acquire)
    }

    /// The bytes a start may still reserve: the last reading's available memory above the
    /// floor, less what is reserved.
    pub fn room_bytes(&self) -> u64 {
        let floor = self.settings.min_available_mib.saturating_mul(MIB);
        self.available
            .load(Ordering::Acquire)
            .saturating_sub(floor)
            .saturating_sub(self.reserved.load(Ordering::Acquire))
    }

    /// What one start of a guest of `guest_mib` reserves.
    pub fn reservation_bytes(&self, guest_mib: u64) -> u64 {
        self.settings
            .start_reserve_mib
            .min(guest_mib)
            .saturating_mul(MIB)
    }

    /// Records a reading: its available memory is what the next starts reserve from, and every
    /// ready reservation whose lapse it reaches is given back. Answers the bytes it gave back.
    pub fn record_reading(&self, reading: &MemoryReading) -> u64 {
        self.available
            .store(reading.available_bytes, Ordering::Release);
        let sequence = self.readings.fetch_add(1, Ordering::AcqRel) + 1;
        let mut lapsed = 0;
        let mut pending = self.pending.lock();
        pending.retain(|entry| {
            if entry.lapse_at > sequence {
                return true;
            }
            lapsed += self.give_back_cell(&entry.cell);
            false
        });
        lapsed
    }

    fn refuse_class(class: SandboxClass, pressure: PressureLevel) -> Result<(), Refusal> {
        if class == SandboxClass::BestEffort && pressure >= PressureLevel::High {
            return Err(Refusal::capacity(
                "HOST_PRESSURE: a best-effort start is refused at high host pressure",
            ));
        }
        Ok(())
    }

    fn short(&self, bytes: u64) -> Refusal {
        Refusal::capacity(format!(
            "{HOST_MEMORY_SHORT}: asked {} MiB, left {} MiB above the floor",
            bytes.div_ceil(MIB),
            self.room_bytes() / MIB
        ))
    }

    /// Checks an offer without reserving, beside the `promised` bytes the live offers' starts
    /// will reserve: the refusal a start would meet now, if any.
    pub fn check(
        &self,
        class: SandboxClass,
        pressure: PressureLevel,
        guest_mib: u64,
        promised: u64,
    ) -> std::result::Result<(), Refusal> {
        Self::refuse_class(class, pressure)?;
        let bytes = self.reservation_bytes(guest_mib);
        if bytes.saturating_add(promised) > self.room_bytes() {
            return Err(self.short(bytes));
        }
        Ok(())
    }

    /// Reserves a start's share of host memory, or refuses it as retryable capacity.
    pub fn reserve(
        &self,
        class: SandboxClass,
        pressure: PressureLevel,
        guest_mib: u64,
    ) -> std::result::Result<MemoryReservation, Refusal> {
        Self::refuse_class(class, pressure)?;
        let bytes = self.reservation_bytes(guest_mib);
        let floor = self.settings.min_available_mib.saturating_mul(MIB);
        let mut reserved = self.reserved.load(Ordering::Acquire);
        loop {
            let room = self
                .available
                .load(Ordering::Acquire)
                .saturating_sub(floor)
                .saturating_sub(reserved);
            if bytes > room {
                return Err(self.short(bytes));
            }
            match self.reserved.compare_exchange_weak(
                reserved,
                reserved + bytes,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(current) => reserved = current,
            }
        }
        Ok(MemoryReservation {
            bytes,
            cell: Arc::new(AtomicU64::new(bytes)),
        })
    }

    /// Reserves for a create that redeems an offer: the offer was checked, so this is never
    /// refused, even where it takes the room below the floor.
    pub fn reserve_redeemed(&self, guest_mib: u64) -> MemoryReservation {
        let bytes = self.reservation_bytes(guest_mib);
        self.reserved.fetch_add(bytes, Ordering::AcqRel);
        MemoryReservation {
            bytes,
            cell: Arc::new(AtomicU64::new(bytes)),
        }
    }

    /// The guest is ready: its reservation lapses at the reading after next.
    pub fn guest_ready(&self, reservation: &MemoryReservation) {
        if !reservation.is_held() {
            return;
        }
        let mut pending = self.pending.lock();
        // Read under the lock, so a reading recorded meanwhile cannot lapse it early.
        let lapse_at = self.readings.load(Ordering::Acquire) + LAPSE_AFTER_READINGS;
        pending.push(Pending {
            lapse_at,
            cell: Arc::clone(&reservation.cell),
        });
    }

    /// Gives a reservation back at once: the start failed, or its VMM was reaped before the
    /// reservation lapsed. Answers the bytes given back: 0 when it was already given back.
    pub fn give_back(&self, reservation: &MemoryReservation) -> u64 {
        self.give_back_cell(&reservation.cell)
    }

    fn give_back_cell(&self, cell: &AtomicU64) -> u64 {
        let bytes = cell.swap(0, Ordering::AcqRel);
        if bytes != 0 {
            self.reserved.fetch_sub(bytes, Ordering::AcqRel);
        }
        bytes
    }
}

#[cfg(test)]
#[path = "host_memory.test.rs"]
mod tests;

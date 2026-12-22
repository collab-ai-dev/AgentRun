use std::sync::Arc;
use std::thread;

use super::*;

const GIB: u64 = 1 << 30;

fn reading(available_bytes: u64) -> MemoryReading {
    MemoryReading {
        total_bytes: 64 * GIB,
        available_bytes,
        stall_centipercent: 0,
    }
}

fn admission(available_bytes: u64) -> HostMemoryAdmission {
    HostMemoryAdmission::new(HostMemorySettings::default(), &reading(available_bytes)).unwrap()
}

const LS: SandboxClass = SandboxClass::LatencySensitive;
const BE: SandboxClass = SandboxClass::BestEffort;

#[test]
fn a_start_reserves_the_smaller_of_the_start_reserve_and_its_memory() {
    let host = admission(8 * GIB);
    assert_eq!(host.reservation_bytes(2_048), 256 * MIB);
    assert_eq!(host.reservation_bytes(128), 128 * MIB);
    assert_eq!(host.reservation_bytes(256), 256 * MIB);
    let reservation = host.reserve(LS, PressureLevel::Normal, 128).unwrap();
    assert_eq!(reservation.bytes(), 128 * MIB);
    assert_eq!(host.reserved_bytes(), 128 * MIB);
    assert!(reservation.is_held());
}

#[test]
fn reservations_stop_exactly_at_the_floor() {
    // 1 GiB floor plus room for exactly four starts of 256 MiB.
    let host = admission(GIB + 4 * 256 * MIB);
    let mut held = Vec::new();
    for _ in 0..4 {
        held.push(host.reserve(LS, PressureLevel::Normal, 2_048).unwrap());
    }
    assert_eq!(host.room_bytes(), 0);
    let refusal = host.reserve(LS, PressureLevel::Normal, 2_048).unwrap_err();
    assert_eq!(refusal.code(), crate::RefusalCode::CapacityUnavailable);
    assert_eq!(
        refusal.detail(),
        "HOST_MEMORY_SHORT: asked 256 MiB, left 0 MiB above the floor"
    );
    // A smaller guest does not fit either.
    assert!(host.reserve(LS, PressureLevel::Normal, 1).is_err());
    // Giving one back makes room for exactly one more.
    assert_eq!(host.give_back(&held[0]), 256 * MIB);
    assert!(host.reserve(LS, PressureLevel::Normal, 2_048).is_ok());
}

#[test]
fn a_host_below_its_floor_admits_nothing() {
    let host = admission(GIB - 1);
    assert!(host.reserve(LS, PressureLevel::Normal, 1).is_err());
    assert!(host.check(LS, PressureLevel::Normal, 1, 0).is_err());
    let at_floor = admission(GIB);
    assert!(at_floor.reserve(LS, PressureLevel::Normal, 1).is_err());
    let one_mib_above = admission(GIB + MIB);
    assert!(one_mib_above.reserve(LS, PressureLevel::Normal, 1).is_ok());
}

#[test]
fn a_best_effort_start_is_refused_at_high_pressure() {
    let host = admission(32 * GIB);
    assert!(host.reserve(BE, PressureLevel::Elevated, 512).is_ok());
    for pressure in [PressureLevel::High, PressureLevel::Critical] {
        let refusal = host.reserve(BE, pressure, 512).unwrap_err();
        assert!(refusal.detail().starts_with("HOST_PRESSURE"), "{refusal}");
        assert!(host.check(BE, pressure, 512, 0).is_err());
        assert!(host.reserve(LS, pressure, 512).is_ok());
    }
}

#[test]
fn an_offer_is_checked_without_reserving_and_its_create_is_never_refused() {
    let host = admission(GIB + 256 * MIB);
    host.check(LS, PressureLevel::Normal, 2_048, 0).unwrap();
    // What the live offers promised is not promised twice.
    let promised = host.room_bytes() - host.reservation_bytes(2_048);
    host.check(LS, PressureLevel::Normal, 2_048, promised)
        .unwrap();
    assert!(
        host.check(LS, PressureLevel::Normal, 2_048, promised + 1)
            .is_err()
    );
    assert_eq!(host.reserved_bytes(), 0);
    let first = host.reserve(LS, PressureLevel::Normal, 2_048).unwrap();
    assert!(host.check(LS, PressureLevel::Normal, 2_048, 0).is_err());
    // The create that redeems the offer reserves past the floor.
    let redeemed = host.reserve_redeemed(2_048);
    assert_eq!(redeemed.bytes(), 256 * MIB);
    assert_eq!(host.reserved_bytes(), 512 * MIB);
    assert_eq!(host.room_bytes(), 0);
    host.give_back(&first);
    host.give_back(&redeemed);
    assert_eq!(host.reserved_bytes(), 0);
}

#[test]
fn a_ready_guests_reservation_lapses_at_the_reading_after_next() {
    let host = admission(8 * GIB);
    let reservation = host.reserve(LS, PressureLevel::Normal, 2_048).unwrap();
    // Readings before the guest is ready lapse nothing.
    assert_eq!(host.record_reading(&reading(8 * GIB)), 0);
    host.guest_ready(&reservation);
    // The next reading may predate the guest's memory: still held.
    assert_eq!(host.record_reading(&reading(7 * GIB)), 0);
    assert!(reservation.is_held());
    assert_eq!(host.reserved_bytes(), 256 * MIB);
    // The one after lapses it.
    assert_eq!(host.record_reading(&reading(7 * GIB)), 256 * MIB);
    assert!(!reservation.is_held());
    assert_eq!(host.reserved_bytes(), 0);
    // A later give back (the VMM reaped) gives nothing twice.
    assert_eq!(host.give_back(&reservation), 0);
    assert_eq!(host.reserved_bytes(), 0);
}

#[test]
fn a_guest_that_ends_before_its_lapse_gives_back_once() {
    let host = admission(8 * GIB);
    let reservation = host.reserve(LS, PressureLevel::Normal, 2_048).unwrap();
    host.guest_ready(&reservation);
    assert_eq!(host.give_back(&reservation), 256 * MIB);
    assert_eq!(host.record_reading(&reading(8 * GIB)), 0);
    assert_eq!(host.record_reading(&reading(8 * GIB)), 0);
    assert_eq!(host.reserved_bytes(), 0);
    // Ready after it was given back schedules nothing.
    host.guest_ready(&reservation);
    assert_eq!(host.record_reading(&reading(8 * GIB)), 0);
    assert_eq!(host.record_reading(&reading(8 * GIB)), 0);
}

#[test]
fn a_new_reading_moves_the_room() {
    let host = admission(2 * GIB);
    let _held = host.reserve(LS, PressureLevel::Normal, 2_048).unwrap();
    assert_eq!(host.room_bytes(), GIB - 256 * MIB);
    host.record_reading(&reading(GIB + 100 * MIB));
    // Below the reservations: no room, no underflow.
    assert_eq!(host.room_bytes(), 0);
    assert_eq!(host.readings(), 2);
}

#[test]
fn settings_of_zero_are_refused() {
    let zero_floor = HostMemorySettings {
        min_available_mib: 0,
        start_reserve_mib: 256,
    };
    assert!(HostMemoryAdmission::new(zero_floor, &reading(GIB)).is_err());
    let zero_reserve = HostMemorySettings {
        min_available_mib: 1_024,
        start_reserve_mib: 0,
    };
    assert!(HostMemoryAdmission::new(zero_reserve, &reading(GIB)).is_err());
}

#[test]
fn used_memory_is_measured_in_millionths() {
    assert_eq!(reading(64 * GIB).used_ppm(), 0);
    assert_eq!(reading(0).used_ppm(), 1_000_000);
    assert_eq!(reading(16 * GIB).used_ppm(), 750_000);
    let empty = MemoryReading::default();
    assert_eq!(empty.used_ppm(), 0);
    let over = MemoryReading {
        total_bytes: GIB,
        available_bytes: 2 * GIB,
        stall_centipercent: 0,
    };
    assert_eq!(over.used_ppm(), 0);
}

#[test]
fn concurrent_starts_never_reserve_past_the_floor() {
    // Room for exactly 100 starts of 256 MiB.
    let host = Arc::new(admission(GIB + 100 * 256 * MIB));
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let host = Arc::clone(&host);
            thread::spawn(move || {
                let mut won = Vec::new();
                for _ in 0..50 {
                    if let Ok(reservation) = host.reserve(LS, PressureLevel::Normal, 2_048) {
                        won.push(reservation);
                    }
                }
                won
            })
        })
        .collect();
    let won: Vec<MemoryReservation> = threads
        .into_iter()
        .flat_map(|handle| handle.join().unwrap())
        .collect();
    assert_eq!(won.len(), 100);
    assert_eq!(host.reserved_bytes(), 100 * 256 * MIB);
    assert_eq!(host.room_bytes(), 0);
    let given: u64 = won.iter().map(|r| host.give_back(r)).sum();
    assert_eq!(given, 100 * 256 * MIB);
    assert_eq!(host.reserved_bytes(), 0);
}

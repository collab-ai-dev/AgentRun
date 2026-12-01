use super::*;

#[test]
fn the_counter_is_read_by_its_control_code() {
    assert_eq!(VM_GENERATION_IOCTL, 0x0032_C004);
    assert!(generation_of(&[0; 16]).is_err());
    assert!(generation_of(&[1; 15]).is_err());
    assert_eq!(generation_of(&[7; 16]).unwrap(), [7; 16]);
}

#[test]
fn unix_time_converts_to_utc() {
    assert_eq!(
        utc_of(0),
        UtcTime {
            year: 1970,
            month: 1,
            day_of_week: 4,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        }
    );
    // 2024-02-29T23:59:58.123Z, a Thursday.
    assert_eq!(
        utc_of(1_709_251_198_123_456_789),
        UtcTime {
            year: 2024,
            month: 2,
            day_of_week: 4,
            day: 29,
            hour: 23,
            minute: 59,
            second: 58,
            milliseconds: 123,
        }
    );
    // 2026-12-02T08:30:00Z, a Wednesday.
    let time = utc_of(1_796_200_200_000_000_000);
    assert_eq!(
        (
            time.year,
            time.month,
            time.day,
            time.day_of_week,
            time.hour,
            time.minute
        ),
        (2026, 12, 2, 3, 8, 30)
    );
}

#[test]
fn the_system_volume_is_writable_ntfs_with_an_identity() {
    let volume = r"\\?\Volume{0f8e2a6b-0000-0000-0000-100000000000}\";
    let state = system_volume("C:", volume, "NTFS", 0x2).unwrap();
    assert_eq!(state.transport, RootfsTransport::WholeDisk);
    assert_eq!(state.source, volume);
    assert!(system_volume("C:", volume, "FAT32", 0).is_err());
    assert!(system_volume("C:", volume, "NTFS", FILE_READ_ONLY_VOLUME).is_err());
    assert!(system_volume("C:", "", "NTFS", 0).is_err());
}

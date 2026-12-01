//! The guest's clocks: the realtime clock the node sets to the nanosecond, and the uptime the
//! boot marks count in.

/// Sets the realtime clock to `unix_nanos` since the Unix epoch. Needs root.
pub fn set_realtime(unix_nanos: u64) -> std::io::Result<()> {
    let time = rustix::time::Timespec {
        tv_sec: i64::try_from(unix_nanos / 1_000_000_000).unwrap_or(i64::MAX),
        tv_nsec: i64::try_from(unix_nanos % 1_000_000_000).unwrap_or(0),
    };
    rustix::time::clock_settime(rustix::time::ClockId::Realtime, time).map_err(Into::into)
}

/// Microseconds the monotonic clock counted since the guest booted.
pub fn uptime_us() -> u64 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    u64::try_from(now.tv_sec)
        .unwrap_or(0)
        .saturating_mul(1_000_000)
        .saturating_add(u64::try_from(now.tv_nsec / 1000).unwrap_or(0))
}

/// Nanoseconds since the Unix epoch, by the guest's clock.
pub fn unix_nanos() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX)
        })
}

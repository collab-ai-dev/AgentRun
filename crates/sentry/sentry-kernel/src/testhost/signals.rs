//! The test host's part of the signals subsystem: the watcher's events and guest timers that
//! expire by the test host's own monotonic clock.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::Duration;

use super::{TestHost, locked};
use crate::platform::{CLOCK_MONOTONIC, Errno, HostCore, SysResult};
use crate::signals::{AsyncEvent, HostEvents, HostSignals};

/// The first guest timer's ID.
pub const FD_TIMERS: i32 = 900;

/// One guest timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostTimer {
    pub clock: i32,
    pub key: u64,
    /// The next expiry on the test host's monotonic clock; `None` while disarmed.
    pub next_ns: Option<u64>,
    pub interval_ns: u64,
}

#[derive(Debug, Default)]
struct State {
    prepared: usize,
    next: i32,
    timers: HashMap<i32, HostTimer>,
    deleted: Vec<i32>,
    events: VecDeque<AsyncEvent>,
    alarm_clocks: bool,
    armed: Vec<i32>,
}

/// The signals subsystem's scripts.
#[derive(Debug, Default)]
pub struct SignalScript {
    state: Mutex<State>,
}

impl SignalScript {
    /// Queues an event for the watcher's next take.
    pub fn push_event(&self, event: AsyncEvent) {
        locked(&self.state).events.push_back(event);
    }

    /// The guest timer of `id`.
    pub fn timer(&self, id: i32) -> Option<HostTimer> {
        locked(&self.state).timers.get(&id).copied()
    }

    /// The live guest timers.
    pub fn timers(&self) -> Vec<(i32, HostTimer)> {
        let mut v: Vec<_> = locked(&self.state)
            .timers
            .iter()
            .map(|(k, v)| (*k, *v))
            .collect();
        v.sort_by_key(|(k, _)| *k);
        v
    }

    /// The guest timers deleted so far.
    pub fn deleted(&self) -> Vec<i32> {
        locked(&self.state).deleted.clone()
    }

    /// The real descriptors armed with the watcher.
    pub fn armed(&self) -> Vec<i32> {
        locked(&self.state).armed.clone()
    }

    /// How many times the watcher was prepared.
    pub fn prepared(&self) -> usize {
        locked(&self.state).prepared
    }

    /// Makes the alarm clocks answer a resolution.
    pub fn set_alarm_clocks(&self, on: bool) {
        locked(&self.state).alarm_clocks = on;
    }
}

fn ns(s: i64, n: i64) -> u64 {
    (s.max(0) as u64)
        .saturating_mul(1_000_000_000)
        .saturating_add(n.max(0) as u64)
}

fn pair(v: u64) -> (i64, i64) {
    ((v / 1_000_000_000) as i64, (v % 1_000_000_000) as i64)
}

impl TestHost {
    fn mono_ns(&self) -> u64 {
        self.clock_gettime(CLOCK_MONOTONIC)
            .map(|(s, n)| ns(s, n))
            .unwrap_or(0)
    }

    /// Moves every expired guest timer to the events: its overrun is its missed expirations.
    fn expire(&self, st: &mut State) {
        let now = self.mono_ns();
        let mut fired = Vec::new();
        for t in st.timers.values_mut() {
            let Some(next) = t.next_ns else {
                continue;
            };
            if now < next {
                continue;
            }
            let missed = match (now - next).checked_div(t.interval_ns) {
                None => {
                    t.next_ns = None;
                    0
                }
                Some(m) => {
                    t.next_ns = Some(next.saturating_add((m + 1).saturating_mul(t.interval_ns)));
                    m
                }
            };
            fired.push(AsyncEvent::Timer {
                key: t.key,
                overrun: missed.min(i32::MAX as u64) as i32,
            });
        }
        st.events.extend(fired);
    }
}

impl HostSignals for TestHost {
    fn async_prepare(&self) -> SysResult<()> {
        locked(&self.signals.state).prepared += 1;
        Ok(())
    }

    fn async_poll(&self, timeout_ns: Option<u64>) -> SysResult<bool> {
        {
            let mut st = locked(&self.signals.state);
            self.expire(&mut st);
            if !st.events.is_empty() {
                return Ok(true);
            }
        }
        let d = timeout_ns.map_or(Duration::from_millis(1), |t| {
            Duration::from_nanos(t).min(Duration::from_millis(1))
        });
        std::thread::sleep(d);
        let mut st = locked(&self.signals.state);
        self.expire(&mut st);
        Ok(!st.events.is_empty())
    }

    fn async_arm(&self, fd: i32, on: bool) -> SysResult<()> {
        let mut st = locked(&self.signals.state);
        if on {
            st.armed.push(fd);
        } else {
            st.armed.retain(|&f| f != fd);
        }
        Ok(())
    }

    fn async_take(&self, out: &mut HostEvents) -> SysResult<()> {
        let mut st = locked(&self.signals.state);
        self.expire(&mut st);
        out.extend(st.events.drain(..));
        Ok(())
    }

    fn timer_create(&self, clock: i32, key: u64) -> SysResult<i32> {
        let mut st = locked(&self.signals.state);
        let id = FD_TIMERS + st.next;
        st.next += 1;
        st.timers.insert(
            id,
            HostTimer {
                clock,
                key,
                next_ns: None,
                interval_ns: 0,
            },
        );
        Ok(id)
    }

    fn timer_settime(&self, id: i32, flags: u32, new: [i64; 4]) -> SysResult<[i64; 4]> {
        let now = self.mono_ns();
        let clock_now = |clock: i32| {
            self.clock_gettime(clock as u32)
                .map(|(s, n)| ns(s, n))
                .unwrap_or(now)
        };
        let mut st = locked(&self.signals.state);
        let t = st.timers.get_mut(&id).ok_or(Errno::EINVAL)?;
        let left = t.next_ns.map_or(0, |n| n.saturating_sub(now).max(1));
        let (is, ins) = pair(t.interval_ns);
        let (vs, vns) = pair(left);
        let old = [is, ins, vs, vns];
        let value = ns(new[2], new[3]);
        t.interval_ns = ns(new[0], new[1]);
        t.next_ns = if value == 0 {
            None
        } else if flags & 1 != 0 {
            Some(now.saturating_add(value.saturating_sub(clock_now(t.clock))))
        } else {
            Some(now.saturating_add(value))
        };
        Ok(old)
    }

    fn timer_gettime(&self, id: i32) -> SysResult<[i64; 4]> {
        let now = self.mono_ns();
        let st = locked(&self.signals.state);
        let t = st.timers.get(&id).ok_or(Errno::EINVAL)?;
        let left = t.next_ns.map_or(0, |n| n.saturating_sub(now).max(1));
        let (is, ins) = pair(t.interval_ns);
        let (vs, vns) = pair(left);
        Ok([is, ins, vs, vns])
    }

    fn timer_delete(&self, id: i32) {
        let mut st = locked(&self.signals.state);
        if st.timers.remove(&id).is_some() {
            st.deleted.push(id);
        }
    }

    fn clock_getres(&self, clock: i32) -> SysResult<(i64, i64)> {
        match clock {
            8 | 9 if !locked(&self.signals.state).alarm_clocks => Err(Errno::EINVAL),
            0..=9 | 11 => Ok((0, 1)),
            _ => Err(Errno::EINVAL),
        }
    }

    fn timerfd_gettime(&self, fd: i32) -> SysResult<[i64; 4]> {
        if fd == super::FD_TIMERFD {
            Ok([0; 4])
        } else {
            Err(Errno::EINVAL)
        }
    }

    fn adjtimex(&self, record: &mut [u8; 208]) -> SysResult<i32> {
        // The status word at 20: STA_PLL is clear; the state is TIME_OK.
        record[20..24].copy_from_slice(&0i32.to_ne_bytes());
        Ok(0)
    }
}

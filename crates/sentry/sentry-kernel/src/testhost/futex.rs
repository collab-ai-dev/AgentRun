//! The test host's part of the futexes: a waiter table whose counts a test reads, and the atomic
//! operation on a space's memory.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use super::{TestSpace, locked};
use crate::futex::{AtomicOp, SpaceFutex};
use crate::platform::{Errno, SpaceCore, SysResult};

/// The waiter counts of every test space, by (space, address): a test space has no field of the
/// futexes' own.
static COUNTS: LazyLock<Mutex<HashMap<(usize, u64), i64>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

impl TestSpace {
    /// The waiter count of the private word at `addr`.
    pub fn futex_count(&self, addr: u64) -> i64 {
        locked(&COUNTS)
            .get(&(self.id(), addr))
            .copied()
            .unwrap_or(0)
    }

    /// Reads the word at `addr`.
    pub fn word(&self, addr: u64) -> u32 {
        let m = locked(&self.memory);
        let b: [u8; 4] = std::array::from_fn(|i| m.get(&(addr + i as u64)).copied().unwrap_or(0));
        u32::from_ne_bytes(b)
    }
}

impl SpaceFutex for TestSpace {
    fn futex_table(&self) -> bool {
        true
    }

    fn futex_waiters(&self, addr: u64, delta: i32) {
        *locked(&COUNTS).entry((self.id(), addr)).or_insert(0) += i64::from(delta);
    }

    fn futex_atomic(&self, addr: u64, op: AtomicOp) -> SysResult<u32> {
        if self.faults(addr, 4) {
            return Err(Errno::EFAULT);
        }
        let mut m = locked(&self.memory);
        let b: [u8; 4] = std::array::from_fn(|i| m.get(&(addr + i as u64)).copied().unwrap_or(0));
        let old = u32::from_ne_bytes(b);
        let new = op.apply(old);
        for (i, byte) in new.to_ne_bytes().iter().enumerate() {
            m.insert(addr + i as u64, *byte);
        }
        Ok(old)
    }
}

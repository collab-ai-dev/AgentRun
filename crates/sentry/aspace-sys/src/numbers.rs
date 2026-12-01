//! A space's pages of numbers, one 64-bit number slot for each descriptor number of the
//! application, and the waiter table of its private futexes.

/// Number slots in one page.
pub const SLOTS_PER_PAGE: usize = 512;
/// Pages of numbers a space has at most.
pub const MAX_PAGES: usize = 512;
/// Numbers 0 to 262,143 have a slot; a higher number's calls exit to the sentry.
pub const MAX_NUMBERS: u64 = (SLOTS_PER_PAGE * MAX_PAGES) as u64;
/// The space descriptor offset of page 0 of the numbers; page `k` is at `+ k * 4096`.
pub const NUMBERS_OFFSET: u64 = 0x20000;
/// The space descriptor offset of the waiter table.
pub const WAITER_TABLE_OFFSET: u64 = 0x10000;
/// `u32` counts in the waiter table.
pub const WAITER_SLOTS: usize = 1024;
/// The multiplier of the waiter table's hash.
pub const WAITER_HASH: u64 = 0x9e37_79b9_7f4a_7c15;

/// The descriptor bits of a slot that name a sink.
pub const SINK: u32 = 0xF_FFFF;
const DESCRIPTOR_BITS: u32 = 20;
const DESCRIPTOR_MASK: u64 = (1 << DESCRIPTOR_BITS) - 1;
/// The highest serial number a slot holds (44 bits).
pub const MAX_SERIAL: u64 = (1 << (64 - DESCRIPTOR_BITS)) - 1;

/// The page and the slot within it of descriptor number `n`, or `None` past [`MAX_NUMBERS`].
pub const fn slot_of(n: u64) -> Option<(usize, usize)> {
    if n >= MAX_NUMBERS {
        None
    } else {
        Some((
            (n / SLOTS_PER_PAGE as u64) as usize,
            (n % SLOTS_PER_PAGE as u64) as usize,
        ))
    }
}

/// The space descriptor offset that maps page `k` of the numbers.
pub const fn page_offset(k: usize) -> u64 {
    NUMBERS_OFFSET + (k as u64) * 4096
}

/// The waiter table slot of a futex address: `((addr >> 2) * 0x9e3779b97f4a7c15) >> 54`.
pub const fn waiter_slot(addr: u64) -> usize {
    ((addr >> 2).wrapping_mul(WAITER_HASH) >> 54) as usize
}

/// What a number slot names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    /// Nothing (a slot of 0).
    Nothing,
    /// A real descriptor of the sentry (the slot holds it plus one).
    File { fd: i32, serial: u64 },
    /// A sink: a `write` answers its count and reads no byte.
    Sink { serial: u64 },
}

/// One number slot: bits 0 to 19 a descriptor of the sentry plus one, or [`SINK`]; bits 20 to 63
/// a serial number the sentry gives no other slot for its whole life.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NumberSlot(pub u64);

impl NumberSlot {
    /// The empty slot.
    pub const EMPTY: NumberSlot = NumberSlot(0);

    /// A slot that names real descriptor `fd`, or `None` when its number plus one is not below
    /// [`SINK`], the fd is negative, or the serial does not fit.
    pub const fn file(fd: i32, serial: u64) -> Option<NumberSlot> {
        if fd < 0 || (fd as u64) + 1 >= SINK as u64 || serial > MAX_SERIAL {
            return None;
        }
        Some(NumberSlot((serial << DESCRIPTOR_BITS) | (fd as u64 + 1)))
    }

    /// A slot that names a sink, or `None` when the serial does not fit.
    pub const fn sink(serial: u64) -> Option<NumberSlot> {
        if serial > MAX_SERIAL {
            return None;
        }
        Some(NumberSlot((serial << DESCRIPTOR_BITS) | SINK as u64))
    }

    /// What the slot names.
    pub const fn named(self) -> Named {
        if self.0 == 0 {
            return Named::Nothing;
        }
        let low = (self.0 & DESCRIPTOR_MASK) as u32;
        let serial = self.0 >> DESCRIPTOR_BITS;
        if low == SINK {
            Named::Sink { serial }
        } else if low == 0 {
            // A serial with no descriptor names nothing the switcher can take.
            Named::Nothing
        } else {
            Named::File {
                fd: (low - 1) as i32,
                serial,
            }
        }
    }
}

#[cfg(test)]
#[path = "numbers.test.rs"]
mod tests;

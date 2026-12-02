// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A guest's move of a memory BAR between a PCI segment's two windows.
//!
//! A guest may place a memory BAR anywhere its type allows: macOS's PCI
//! configurator moves each virtio device's 64-bit BAR below 4 GiB, into the
//! segment's 32-bit window. A move is therefore served from whichever window
//! holds the range (the 32-bit window first, then the 64-bit one), whatever
//! the BAR's type. Within one window the range moves, aligned to its length.
//! Across windows the new range is allocated in the target window first and
//! only then is the old one freed, so a refused allocation leaves the old
//! range in place. A move from or to a range outside both windows is
//! refused and the old range stays allocated.

use std::io;

use vm_allocator::AddressAllocator;
use vm_memory::GuestAddress;

use super::AddressManager;

/// One of a segment's two MMIO windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Window {
    Mmio32,
    Mmio64,
}

/// Whether the whole of `[base, base + len)` lies inside `allocator`'s window.
fn holds(allocator: &AddressAllocator, base: u64, len: u64) -> bool {
    let Some(last) = len.checked_sub(1).and_then(|span| base.checked_add(span)) else {
        return false;
    };
    allocator.base().0 <= base && last <= allocator.end().0
}

fn window(
    mmio32: &AddressAllocator,
    mmio64: &AddressAllocator,
    base: u64,
    len: u64,
) -> Option<Window> {
    if holds(mmio32, base, len) {
        Some(Window::Mmio32)
    } else if holds(mmio64, base, len) {
        Some(Window::Mmio64)
    } else {
        None
    }
}

/// Moves `len` bytes allocated at `old` in `source` to `new` in `target`.
/// The new range is taken before the old one is freed; nothing changes
/// unless both succeed.
fn move_across(
    source: &mut AddressAllocator,
    target: &mut AddressAllocator,
    old: GuestAddress,
    new: GuestAddress,
    len: u64,
) -> bool {
    // `free` of a range the allocator does not hold does nothing, so check
    // first that `source` holds exactly this range: moving a range onto
    // itself succeeds only then, and changes nothing.
    if source.move_range(old, old, len, None).is_none() {
        return false;
    }
    if target.allocate(Some(new), len, Some(len)).is_none() {
        return false;
    }
    source.free(old, len);
    true
}

/// Moves the allocation of a memory BAR of `len` bytes from `old_base` to
/// `new_base` within one segment's windows. On a refusal both windows are
/// as they were.
fn move_range(
    mmio32: &mut AddressAllocator,
    mmio64: &mut AddressAllocator,
    old_base: u64,
    new_base: u64,
    len: u64,
) -> io::Result<()> {
    let from = window(mmio32, mmio64, old_base, len).ok_or_else(|| {
        io::Error::other(format!(
            "MMIO BAR range {old_base:#x} of {len:#x} bytes lies in no window of its segment"
        ))
    })?;
    let to = window(mmio32, mmio64, new_base, len).ok_or_else(|| {
        io::Error::other(format!(
            "Cannot move MMIO BAR to {new_base:#x}: {len:#x} bytes there lie in no window of its segment"
        ))
    })?;
    let (old, new) = (GuestAddress(old_base), GuestAddress(new_base));
    let moved = match (from, to) {
        (Window::Mmio32, Window::Mmio32) => mmio32.move_range(old, new, len, Some(len)).is_some(),
        (Window::Mmio64, Window::Mmio64) => mmio64.move_range(old, new, len, Some(len)).is_some(),
        (Window::Mmio32, Window::Mmio64) => move_across(mmio32, mmio64, old, new, len),
        (Window::Mmio64, Window::Mmio32) => move_across(mmio64, mmio32, old, new, len),
    };
    if moved {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "Cannot move MMIO BAR address range from {old_base:#x} to {new_base:#x}"
        )))
    }
}

/// Moves the allocation of a memory BAR of segment `segment`, of either
/// type, from `old_base` to `new_base`.
pub(super) fn move_bar_range(
    manager: &AddressManager,
    segment: u16,
    old_base: u64,
    new_base: u64,
    len: u64,
) -> io::Result<()> {
    let segment = usize::from(segment);
    let (Some(mmio32), Some(mmio64)) = (
        manager.pci_mmio32_allocators.get(segment),
        manager.pci_mmio64_allocators.get(segment),
    ) else {
        return Err(io::Error::other(format!(
            "No MMIO windows for PCI segment {segment}"
        )));
    };
    // The 32-bit window's lock is taken first, as everywhere else.
    let mut mmio32 = mmio32.lock().unwrap();
    let mut mmio64 = mmio64.lock().unwrap();
    move_range(&mut mmio32, &mut mmio64, old_base, new_base, len)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The x86_64 layout: the 32-bit device area at 3 GiB, 640 MiB long, and
    // a 64-bit window above guest RAM.
    const MMIO32_BASE: u64 = 0xc000_0000;
    const MMIO32_SIZE: u64 = 640 << 20;
    const MMIO64_BASE: u64 = 0x10_0000_0000;
    const MMIO64_SIZE: u64 = 0x10_0000_0000;
    const BAR: u64 = 512 << 10;

    fn windows() -> (AddressAllocator, AddressAllocator) {
        (
            AddressAllocator::new(GuestAddress(MMIO32_BASE), MMIO32_SIZE).unwrap(),
            AddressAllocator::new(GuestAddress(MMIO64_BASE), MMIO64_SIZE).unwrap(),
        )
    }

    /// Whether `[base, base + len)` is free in `allocator` (it is left free).
    fn free(allocator: &mut AddressAllocator, base: u64, len: u64) -> bool {
        let taken = allocator.allocate(Some(GuestAddress(base)), len, None);
        if taken.is_some() {
            allocator.free(GuestAddress(base), len);
        }
        taken.is_some()
    }

    fn allocated(allocator: &mut AddressAllocator, base: u64, len: u64) -> bool {
        // Moving a range onto itself succeeds only for a range held exactly.
        allocator
            .move_range(GuestAddress(base), GuestAddress(base), len, None)
            .is_some()
    }

    #[test]
    fn a_64_bit_bar_moves_into_the_32_bit_window() {
        let (mut mmio32, mut mmio64) = windows();
        let old = mmio64.allocate(None, BAR, Some(8 << 20)).unwrap().0;
        let new = MMIO32_BASE + 0x100_0000;

        move_range(&mut mmio32, &mut mmio64, old, new, BAR).unwrap();

        assert!(allocated(&mut mmio32, new, BAR));
        assert!(free(&mut mmio64, old, BAR));
    }

    #[test]
    fn a_bar_moves_back_into_the_64_bit_window() {
        let (mut mmio32, mut mmio64) = windows();
        let old = MMIO32_BASE + 0x100_0000;
        mmio32
            .allocate(Some(GuestAddress(old)), BAR, Some(BAR))
            .unwrap();
        let new = MMIO64_BASE + 0x4000_0000;

        move_range(&mut mmio32, &mut mmio64, old, new, BAR).unwrap();

        assert!(allocated(&mut mmio64, new, BAR));
        assert!(free(&mut mmio32, old, BAR));
    }

    #[test]
    fn a_bar_moves_within_each_window() {
        let (mut mmio32, mut mmio64) = windows();
        let old32 = MMIO32_BASE;
        mmio32
            .allocate(Some(GuestAddress(old32)), BAR, Some(BAR))
            .unwrap();
        move_range(&mut mmio32, &mut mmio64, old32, old32 + BAR, BAR).unwrap();
        assert!(allocated(&mut mmio32, old32 + BAR, BAR));
        assert!(free(&mut mmio32, old32, BAR));

        let old64 = MMIO64_BASE;
        mmio64
            .allocate(Some(GuestAddress(old64)), BAR, Some(BAR))
            .unwrap();
        move_range(&mut mmio32, &mut mmio64, old64, old64 + 4 * BAR, BAR).unwrap();
        assert!(allocated(&mut mmio64, old64 + 4 * BAR, BAR));
        assert!(free(&mut mmio64, old64, BAR));
    }

    #[test]
    fn a_move_outside_both_windows_is_refused_and_keeps_the_range() {
        let (mut mmio32, mut mmio64) = windows();
        let old = mmio64.allocate(None, BAR, Some(BAR)).unwrap().0;

        // Below the 32-bit window, past the end of it, and straddling its end.
        for new in [
            0x8000_0000,
            MMIO32_BASE + MMIO32_SIZE,
            MMIO32_BASE + MMIO32_SIZE - BAR / 2,
        ] {
            move_range(&mut mmio32, &mut mmio64, old, new, BAR).unwrap_err();
            assert!(allocated(&mut mmio64, old, BAR));
        }

        // From outside both windows.
        move_range(&mut mmio32, &mut mmio64, 0x8000_0000, MMIO32_BASE, BAR).unwrap_err();
        assert!(free(&mut mmio32, MMIO32_BASE, BAR));
    }

    #[test]
    fn a_move_onto_another_range_is_refused_and_keeps_the_range() {
        let (mut mmio32, mut mmio64) = windows();
        let other = MMIO32_BASE + 0x100_0000;
        mmio32
            .allocate(Some(GuestAddress(other)), BAR, Some(BAR))
            .unwrap();
        let old = mmio64.allocate(None, BAR, Some(BAR)).unwrap().0;

        move_range(&mut mmio32, &mut mmio64, old, other, BAR).unwrap_err();
        assert!(allocated(&mut mmio64, old, BAR));
        assert!(allocated(&mut mmio32, other, BAR));
    }

    #[test]
    fn a_move_to_an_address_not_aligned_to_the_length_is_refused() {
        let (mut mmio32, mut mmio64) = windows();
        let old = mmio64.allocate(None, BAR, Some(BAR)).unwrap().0;

        move_range(&mut mmio32, &mut mmio64, old, MMIO32_BASE + BAR / 2, BAR).unwrap_err();
        assert!(allocated(&mut mmio64, old, BAR));
        assert!(free(&mut mmio32, MMIO32_BASE, 2 * BAR));
    }

    #[test]
    fn a_range_the_window_does_not_hold_is_not_moved() {
        let (mut mmio32, mut mmio64) = windows();
        let held = mmio64.allocate(None, 2 * BAR, Some(BAR)).unwrap().0;

        // Same window and across windows, with the wrong length.
        move_range(&mut mmio32, &mut mmio64, held, MMIO64_BASE, BAR).unwrap_err();
        move_range(&mut mmio32, &mut mmio64, held, MMIO32_BASE, BAR).unwrap_err();
        assert!(allocated(&mut mmio64, held, 2 * BAR));
        assert!(free(&mut mmio32, MMIO32_BASE, BAR));
        assert!(free(&mut mmio64, MMIO64_BASE, BAR));
    }
}

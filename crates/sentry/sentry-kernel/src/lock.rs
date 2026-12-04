//! The core's locks: the standard library's mutex behind one helper.
//!
//! The sentry runs in every guest and takes no dependency it can do without, so its locks are the
//! standard library's; a poisoned lock is recovered only to avoid an `unwrap`, since a panic ends
//! the whole sentry and no survivor sees one. Every lock taken through [`Lock::lock`] or [`keep`]
//! names its class (the guarded type, or an explicit one) and its call site to the lock-order
//! record in tests and in the `lock-order` build.
//!
//! The rules every caller keeps:
//!
//! 1. No signal and no group wake is sent while a lock is held: clone what is needed, unlock,
//!    then interrupt.
//! 2. A value in a lock's place is replaced by [`Lock::swap`], and the old value is dropped after
//!    the lock is released.
//! 3. No guard lives in the head of an `if let`, a `match`, a `while let` or a `for` whose body
//!    takes a lock, calls another module or waits.
//! 4. Ask for the asynchronous watcher before taking a process lock.
//! 5. A thread's own sharing slots (files, filesystem) come before the process state; a
//!    descriptor table or an address map is never taken under the process state.
//! 6. The end of an open file never takes the process table.
//! 7. Two process states held together are taken ancestor (or reaper) first.

#![allow(clippy::disallowed_types)]

use std::fmt;
use std::ops::{Deref, DerefMut};
use std::panic::Location;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};

#[cfg(any(test, feature = "lock-order"))]
use crate::lockorder;

/// A mutex of the core, whose takes the lock-order record sees.
pub struct Lock<T: ?Sized> {
    class: Option<&'static str>,
    inner: Mutex<T>,
}

impl<T> Lock<T> {
    /// A lock whose class is the guarded type's name.
    pub const fn new(value: T) -> Lock<T> {
        Lock {
            class: None,
            inner: Mutex::new(value),
        }
    }

    /// A lock of an explicit class.
    pub const fn with_class(value: T, class: &'static str) -> Lock<T> {
        Lock {
            class: Some(class),
            inner: Mutex::new(value),
        }
    }

    /// The value, with the lock gone.
    pub fn into_inner(self) -> T {
        self.inner
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Puts `value` in the lock's place and hands the old value back, for the caller to drop with
    /// the lock released.
    #[track_caller]
    pub fn swap(&self, value: T) -> T {
        std::mem::replace(&mut *self.lock(), value)
    }
}

impl<T: ?Sized> Lock<T> {
    /// The lock's class in the record.
    pub fn class(&self) -> &'static str {
        self.class.unwrap_or(std::any::type_name::<T>())
    }

    /// Takes the lock.
    #[track_caller]
    pub fn lock(&self) -> Guard<'_, T> {
        let site = Location::caller();
        let addr = self as *const Self as *const () as usize;
        #[cfg(any(test, feature = "lock-order"))]
        lockorder::before_take(self.class(), addr, site);
        let guard = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        #[cfg(any(test, feature = "lock-order"))]
        lockorder::after_take(self.class(), addr, site);
        Guard {
            guard,
            addr,
            _site: site,
        }
    }

    /// Takes the lock if it is free. A try-lock waits for nothing, so the record does not see it.
    pub fn try_lock(&self) -> Option<Guard<'_, T>> {
        let guard = match self.inner.try_lock() {
            Ok(g) => g,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => return None,
        };
        Some(Guard {
            guard,
            addr: 0,
            _site: Location::caller(),
        })
    }

    /// The value, through a unique reference.
    pub fn get_mut(&mut self) -> &mut T {
        self.inner.get_mut().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<T: Default> Default for Lock<T> {
    fn default() -> Lock<T> {
        Lock::new(T::default())
    }
}

impl<T: ?Sized + fmt::Debug> fmt::Debug for Lock<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.inner.try_lock() {
            Ok(g) => f.debug_tuple("Lock").field(&&*g).finish(),
            Err(_) => f.write_str("Lock(<held>)"),
        }
    }
}

/// A held lock. Its drop releases the lock and leaves the record.
pub struct Guard<'a, T: ?Sized> {
    guard: MutexGuard<'a, T>,
    addr: usize,
    _site: &'static Location<'static>,
}

impl<T: ?Sized> Deref for Guard<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.guard
    }
}

impl<T: ?Sized> DerefMut for Guard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.guard
    }
}

impl<T: ?Sized> Drop for Guard<'_, T> {
    fn drop(&mut self) {
        #[cfg(any(test, feature = "lock-order"))]
        if self.addr != 0 {
            lockorder::release(self.addr);
        }
        #[cfg(not(any(test, feature = "lock-order")))]
        let _ = self.addr;
    }
}

impl<T: ?Sized + fmt::Debug> fmt::Debug for Guard<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&**self, f)
    }
}

/// A guard of a lock that is no mutex (a read-write lock of a view's mount table), taken through
/// [`keep`] so the record names its class.
pub struct Kept<G> {
    guard: G,
    addr: usize,
}

impl<G> Deref for Kept<G> {
    type Target = G;

    fn deref(&self) -> &G {
        &self.guard
    }
}

impl<G> DerefMut for Kept<G> {
    fn deref_mut(&mut self) -> &mut G {
        &mut self.guard
    }
}

impl<G> Drop for Kept<G> {
    fn drop(&mut self) {
        #[cfg(any(test, feature = "lock-order"))]
        lockorder::release(self.addr);
        #[cfg(not(any(test, feature = "lock-order")))]
        let _ = self.addr;
    }
}

impl<G: fmt::Debug> fmt::Debug for Kept<G> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.guard.fmt(f)
    }
}

/// Takes a lock that is no mutex: `take` takes it, `class` names it, and `lock` is its address.
#[track_caller]
pub fn keep<'a, L: ?Sized, G>(
    class: &'static str,
    lock: &'a L,
    take: impl FnOnce(&'a L) -> G,
) -> Kept<G> {
    let addr = lock as *const L as *const () as usize;
    #[cfg(any(test, feature = "lock-order"))]
    let site = Location::caller();
    #[cfg(any(test, feature = "lock-order"))]
    lockorder::before_take(class, addr, site);
    let guard = take(lock);
    #[cfg(any(test, feature = "lock-order"))]
    lockorder::after_take(class, addr, site);
    #[cfg(not(any(test, feature = "lock-order")))]
    let _ = class;
    Kept { guard, addr }
}

/// A sharing slot: a lock around a reference to a shared value. A thread takes the slot's lock
/// only to copy the reference, so threads that share the value (by a `clone` flag) share its
/// inner lock, and an `unshare` or an exec replaces the reference.
pub struct Slot<T: ?Sized> {
    inner: Lock<Arc<T>>,
}

impl<T: ?Sized> Slot<T> {
    pub fn new(value: Arc<T>) -> Slot<T> {
        Slot {
            inner: Lock::new(value),
        }
    }

    /// The shared value.
    #[track_caller]
    pub fn get(&self) -> Arc<T> {
        Arc::clone(&self.inner.lock())
    }

    /// Replaces the shared value and hands the old reference back, to drop unlocked.
    #[track_caller]
    pub fn replace(&self, value: Arc<T>) -> Arc<T> {
        self.inner.swap(value)
    }
}

impl<T: ?Sized + fmt::Debug> fmt::Debug for Slot<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Slot").field(&self.inner).finish()
    }
}

#[cfg(test)]
#[path = "lock.test.rs"]
mod tests;

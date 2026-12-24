use core::cell::{RefCell, UnsafeCell};
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicI32, AtomicU32, Ordering};

use crate::sys::{Handle, Result, svc};

static ARBITER: AtomicU32 = AtomicU32::new(0);

pub(crate) fn init() -> Result<()> {
    ARBITER.store(svc::create_address_arbiter()?.0, Ordering::Release);
    Ok(())
}

const FREE: i32 = 1;
const LOCKED: i32 = 0;
const LOCKED_WITH_WAITERS: i32 = -1;

pub struct Mutex<T> {
    state: AtomicI32,
    value: UnsafeCell<T>,
}

unsafe impl<T: Send> Sync for Mutex<T> {}

impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Self { state: AtomicI32::new(FREE), value: UnsafeCell::new(value) }
    }

    pub fn lock(&self) -> MutexGuard<'_, T> {
        let acquired =
            self.state.compare_exchange(FREE, LOCKED, Ordering::Acquire, Ordering::Relaxed).is_ok();
        if !acquired {
            self.lock_contended();
        }
        MutexGuard { mutex: self }
    }

    #[cold]
    fn lock_contended(&self) {
        let arbiter = Handle(ARBITER.load(Ordering::Acquire));
        while self.state.swap(LOCKED_WITH_WAITERS, Ordering::Acquire) != FREE {
            svc::arbiter_wait_while_less(arbiter, self.state.as_ptr(), LOCKED);
        }
    }
}

pub struct MutexGuard<'a, T> {
    mutex: &'a Mutex<T>,
}

impl<T> Deref for MutexGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        unsafe { &*self.mutex.value.get() }
    }
}

impl<T> DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.mutex.value.get() }
    }
}

impl<T> Drop for MutexGuard<'_, T> {
    fn drop(&mut self) {
        if self.mutex.state.swap(FREE, Ordering::Release) == LOCKED_WITH_WAITERS {
            let arbiter = Handle(ARBITER.load(Ordering::Acquire));
            svc::arbiter_wake(arbiter, self.mutex.state.as_ptr(), 1);
        }
    }
}

pub(crate) struct Gate(AtomicI32);

impl Gate {
    const OPEN: i32 = 1;
    const CLOSED: i32 = 0;

    pub const fn new() -> Self {
        Self(AtomicI32::new(Self::OPEN))
    }

    pub fn close(&self) {
        self.0.store(Self::CLOSED, Ordering::Release);
    }

    pub fn open(&self) {
        const EVERYONE: i32 = -1;
        self.0.store(Self::OPEN, Ordering::Release);
        svc::arbiter_wake(Handle(ARBITER.load(Ordering::Acquire)), self.0.as_ptr(), EVERYONE);
    }

    pub fn wait(&self) {
        while self.0.load(Ordering::Acquire) != Self::OPEN {
            let arbiter = Handle(ARBITER.load(Ordering::Acquire));
            svc::arbiter_wait_while_less(arbiter, self.0.as_ptr(), Self::OPEN);
        }
    }
}

pub(crate) const PLUGIN_THREAD_MARK: u32 = 0x2154_5624;

#[cfg(target_arch = "arm")]
pub fn is_plugin_thread() -> bool {
    unsafe { svc::thread_local_storage().read_volatile() == PLUGIN_THREAD_MARK }
}

#[cfg(not(target_arch = "arm"))]
pub fn is_plugin_thread() -> bool {
    true
}

pub(crate) struct Local<T>(RefCell<T>);

unsafe impl<T> Sync for Local<T> {}

impl<T> Local<T> {
    pub const fn new(value: T) -> Self {
        Self(RefCell::new(value))
    }

    pub fn try_with<R>(&self, access: impl FnOnce(&mut T) -> R) -> Option<R> {
        if !is_plugin_thread() {
            return None;
        }
        self.0.try_borrow_mut().ok().map(|mut value| access(&mut value))
    }

    pub fn with<R>(&self, access: impl FnOnce(&mut T) -> R) -> R {
        assert!(is_plugin_thread(), "patches, menus and dialogs cannot be used inside a hook");
        access(&mut self.0.borrow_mut())
    }
}

#[cfg(test)]
pub(crate) fn test_alone() -> impl Drop {
    static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ALONE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_gives_access_and_releases() {
        let mutex = Mutex::new(1);
        *mutex.lock() += 1;
        assert_eq!(*mutex.lock(), 2);
        assert_eq!(mutex.state.load(Ordering::Relaxed), FREE);
    }
}

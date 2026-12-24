use core::sync::atomic::{AtomicU32, Ordering};

use crate::sync::{PLUGIN_THREAD_MARK, is_plugin_thread};
use crate::sys::{is_emulator, svc};
use crate::{frame, heap, osd, tools};

static DEPTH: AtomicU32 = AtomicU32::new(0);

pub(crate) struct Paused {
    is_counted: bool,
}

pub(crate) fn pause() -> Paused {
    let is_counted = is_plugin_thread();
    if is_counted && DEPTH.fetch_add(1, Ordering::Relaxed) == 0 {
        stop_game_threads();
    }
    Paused { is_counted }
}

fn stop_game_threads() {
    let _records = tools::hold_records();
    let _requests = osd::hold_requests();
    let _heap = heap::HEAP.0.lock();
    set_game_threads(true);
}

pub(crate) fn run_until(limit: u32, is_done: impl Fn() -> bool) -> bool {
    const INTERVALS_PER_MILLISECOND: u32 = 4;
    let depth = DEPTH.swap(0, Ordering::Relaxed);
    set_game_threads(false);
    let is_in_time = (0..limit * INTERVALS_PER_MILLISECOND).any(|_| {
        svc::sleep_thread(1_000_000 / i64::from(INTERVALS_PER_MILLISECOND));
        is_done()
    });
    stop_game_threads();
    DEPTH.store(depth, Ordering::Relaxed);
    is_in_time
}

pub(crate) fn settle() {
    const FRAMES: u32 = 2;
    for _ in 0..FRAMES {
        frame::wait();
    }
}

impl Drop for Paused {
    fn drop(&mut self) {
        if self.is_counted && DEPTH.fetch_sub(1, Ordering::Relaxed) == 1 {
            set_game_threads(false);
        }
    }
}

pub(crate) fn is_paused() -> bool {
    DEPTH.load(Ordering::Relaxed) > 0
}

pub(crate) fn force_resume() {
    tools::abandon_stops();
    if DEPTH.swap(0, Ordering::Relaxed) > 0 {
        set_game_threads(false);
    }
}

fn set_game_threads(locked: bool) {
    let result = if is_emulator() {
        svc::schedule_threads_without(locked, PLUGIN_THREAD_MARK)
    } else {
        unsafe { svc::schedule_threads(locked, is_game_thread) }
    };
    if let Err(error) = result {
        crate::log!("ゲームの停止・再開に失敗: {error}");
    }
}

unsafe extern "C" fn is_game_thread(thread: *const u32) -> bool {
    const TLS_POINTER: usize = 0x26;
    unsafe {
        let storage = thread.add(TLS_POINTER).read() as usize as *const u32;
        storage.read() != PLUGIN_THREAD_MARK
    }
}

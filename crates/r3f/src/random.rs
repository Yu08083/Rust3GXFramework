use core::ops::RangeInclusive;
use core::sync::atomic::{AtomicU32, Ordering};

use crate::sys::svc;

pub struct Random;

impl Random {
    pub fn range(range: RangeInclusive<u32>) -> u32 {
        let (start, end) = range.into_inner();
        let count = end.saturating_sub(start).wrapping_add(1);
        if count == 0 { next() } else { start + next() % count }
    }
}

pub(crate) fn next() -> u32 {
    static STATE: AtomicU32 = AtomicU32::new(0);
    let mut state = STATE.load(Ordering::Relaxed);
    if state == 0 {
        state = svc::system_tick() as u32 | 1;
    }
    state ^= state << 13;
    state ^= state >> 17;
    state ^= state << 5;
    STATE.store(state, Ordering::Relaxed);
    state
}

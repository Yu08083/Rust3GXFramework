use alloc::string::{String, ToString};
use core::fmt::Display;
use core::sync::atomic::{AtomicU32, Ordering};

use crate::sync::Local;

struct Running {
    owner: Option<u32>,
    outcome: Option<Result<(), String>>,
}

pub(crate) fn new_owner() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

static RUNNING: Local<Running> = Local::new(Running { owner: None, outcome: None });

pub(crate) fn call(owner: Option<u32>, function: impl FnOnce()) -> Option<Result<(), String>> {
    RUNNING.with(|running| *running = Running { owner, outcome: None });
    function();
    RUNNING.with(|running| {
        running.owner = None;
        running.outcome.take()
    })
}

pub(crate) fn owner() -> Option<u32> {
    RUNNING.with(|running| running.owner)
}

pub(crate) fn record<T, E: Display>(result: Result<T, E>) -> bool {
    let is_ok = result.is_ok();
    let outcome = result.map(drop).map_err(|error| error.to_string());
    RUNNING.with(|running| {
        if let (None, Err(reason)) = (running.owner, &outcome) {
            crate::log!("{reason}");
        }
        if !matches!(running.outcome, Some(Err(_))) {
            running.outcome = Some(outcome);
        }
    });
    is_ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_failure_is_reported() {
        let _alone = crate::sync::test_alone();
        assert_eq!(call(None, || {}), None);
        let outcome = call(Some(3), || {
            assert_eq!(owner(), Some(3));
            assert!(record(Ok::<_, &str>(1)));
            assert!(!record(Err::<(), _>("最初")));
            assert!(!record(Err::<(), _>("次")));
            assert!(record(Ok::<_, &str>(2)));
        });
        assert_eq!(outcome, Some(Err("最初".into())));
        assert_eq!(owner(), None);
    }
}
